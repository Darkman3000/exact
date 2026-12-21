"""Put playable media in the part the app will send."""

import ctypes
import hashlib
import os
import struct
from pathlib import Path

FILM = "apps/shared-elements/assets/motion.mp4"
HASH = "23ad5fe990e03b41c73b1a7c1ebc6a57ed5ad4c9b5d1bd1f60f6f2b6b24e337a"
PART = 5 * 1024**2
TAIL = 1_701_037
SAMPLES = {
    "Opening shot.mp4": (14 * PART + TAIL, 2),
    "Long take.mp4": (821 * PART + TAIL, 821),
}


def boxes(data):
    at = 0
    while at < len(data):
        size, tag = struct.unpack_from(">I4s", data, at)
        header = 16 if size == 1 else 8
        if size == 1:
            size = struct.unpack_from(">Q", data, at + 8)[0]
        end = at + size
        assert size >= header and end <= len(data)
        yield tag, at, at + header, end
        at = end


def relocate(moov, *, first, end, shift):
    tables = []

    def visit(data):
        out = bytearray()
        for tag, _, start, stop in boxes(data):
            body = data[start:stop]
            if tag in (b"moov", b"trak", b"mdia", b"minf", b"stbl"):
                body = visit(body)
            elif tag == b"stco":
                flags, n = struct.unpack_from(">II", body)
                offsets = struct.unpack(f">{n}I", body[8:])
                assert n and all(first <= offset < end for offset in offsets)
                tag = b"co64"
                body = struct.pack(f">II{n}Q", flags, n, *(i + shift for i in offsets))
                tables.append(n)
            out += struct.pack(">I4s", 8 + len(body), tag) + body
        return out

    result = visit(moov)
    assert tables == [10]
    return result


def mark_sparse(file):
    if os.name != "nt":
        return

    import msvcrt
    from ctypes import wintypes as w

    control = ctypes.WinDLL("kernel32", use_last_error=True).DeviceIoControl
    control.argtypes = (
        w.HANDLE, w.DWORD, w.LPVOID, w.DWORD, w.LPVOID, w.DWORD, w.LPDWORD, w.LPVOID,
    )
    control.restype = w.BOOL
    returned = w.DWORD()
    fsctl_set_sparse = 0x900C4
    handle = msvcrt.get_osfhandle(file.fileno())
    if not control(handle, fsctl_set_sparse, None, 0, None, 0, ctypes.byref(returned), None):
        raise ctypes.WinError(ctypes.get_last_error())


def allocated(path):
    if os.name != "nt":
        return path.stat().st_blocks * 512

    from ctypes import wintypes as w

    measure = ctypes.WinDLL("kernel32", use_last_error=True).GetCompressedFileSizeW
    measure.argtypes = (w.LPCWSTR, w.LPDWORD)
    measure.restype = w.DWORD
    high = w.DWORD()
    ctypes.set_last_error(0)
    low = measure(str(path), ctypes.byref(high))
    if low == 0xFFFFFFFF and ctypes.get_last_error():
        raise ctypes.WinError(ctypes.get_last_error())
    return high.value << 32 | low


def pad(file, until, unique_from):
    length = until - file.tell()
    assert length >= 16
    file.write(struct.pack(">I4sQ", 1, b"free", length))
    first = file.tell()

    def fill(a, b):
        a, b = max(a, first), min(b, until)
        while a < b:
            n = min(b - a, 65536)
            file.seek(a)
            file.write(hashlib.shake_256(struct.pack(">Q", a)).digest(n))
            a += n

    # Distinguish both sides of each part boundary, even in sparse regions.
    for edge in range(first // PART * PART, min(until, unique_from) + PART, PART):
        if edge <= unique_from:
            fill(edge - 64, min(edge + 64, unique_from))
    fill(unique_from, until)
    file.seek(until)


def prepare(clip, out):
    original = Path(clip).read_bytes()
    assert hashlib.sha256(original).hexdigest() == HASH
    atoms = list(boxes(original))
    assert [tag for tag, *_ in atoms] == [b"ftyp", b"mdat", b"moov"]
    _, after_type, payload, end = atoms[1]

    size, part = SAMPLES[out.name]
    at = (part - 1) * PART + 123
    moov = relocate(original[end:], first=payload, end=end, shift=at - after_type)
    sparse = size > 2**32
    unique_from = (part - 1) * PART if sparse else 0

    with out.open("xb") as file:
        if sparse:
            mark_sparse(file)
            file.truncate(size)
        file.write(original[:after_type])
        pad(file, at, unique_from)
        file.write(original[after_type:end])
        assert file.tell() < part * PART
        pad(file, size - len(moov), unique_from)
        file.write(moov)

    disk = allocated(out)
    assert out.stat().st_size == size
    if sparse:
        assert at > 2**32

    return {
        "name": out.name, "size": size, "allocated": disk, "mediaInPart": part,
        "original": HASH, "mediaAt": at + payload - after_type, "indexAt": size - len(moov),
    }
