"""Serve the release page, then read the bytes only that page sends."""
import contextlib, hashlib, http.client, http.server, importlib.util, json, os, signal
import subprocess as sp, sys, time, threading
from pathlib import Path
from urllib.parse import urlsplit

root = Path.cwd()
kit, out = root / "kit", root / "results"
repo = Path(sys.argv[1])
site_root = Path(sys.argv[2])
app = Path("/private/tmp/footage-test")/"footage"
movie = root/"Opening shot.mp4"
reader = importlib.util.spec_from_file_location("movie", kit/"sample.py")
sample = importlib.util.module_from_spec(reader)
reader.loader.exec_module(sample)
site = "http://127.0.0.1:18744"
plain = "http://127.0.0.1:18745"
part_url = "http://127.0.0.1:8333/next-part"
received, requests = [], []

def log(what, **fields):
    with (out/"server.jsonl").open("a") as f:
        print(json.dumps(dict(what=what, at=time.time(), **fields)), file=f)

class Peer(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args): pass
    def reply(self, code=200, data=b"", etag=None):
        self.send_response(code)
        kind = "text/html" if self.server.server_port == 18745 else "text/plain"
        self.send_header("Content-Type", kind + "; charset=UTF-8")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Access-Control-Allow-Origin", site)
        self.send_header("Access-Control-Allow-Methods", "GET, PUT")
        self.send_header("Access-Control-Allow-Headers", "content-type, cache-control, pragma")
        self.send_header("Access-Control-Expose-Headers", "ETag")
        if etag: self.send_header("ETag", etag)
        self.end_headers()
        self.wfile.write(data)

    def matches(self, port, path, n):
        return (self.server.server_port == port and self.headers.get("Origin") == site
                and urlsplit(self.path).path == path and not self.headers.get("Transfer-Encoding")
                and self.headers.get("Content-Length", "0") == str(n))

    def do_OPTIONS(self): self.reply(204)

    def do_GET(self):
        if self.matches(18743, f"/link/{movie.stat().st_size}/2", 0):
            requests.append(self.path)
            log("link", path=self.path, bytes=0)
            self.reply(data=part_url.encode())
        elif self.server.server_port == 18745 and self.path == "/":
            self.reply(data=(kit/"plain.html").read_bytes())
        else: self.reply(404)

    def do_PUT(self):
        if not self.matches(8333, "/next-part", sample.PART): return self.reply(400)
        self.connection.settimeout(15)
        data = self.rfile.read(sample.PART)
        tag = '"' + hashlib.md5(data, usedforsecurity=False).hexdigest() + '"'
        with movie.open("rb") as f:
            f.seek(sample.PART)
            ok = data == f.read(sample.PART)
        log("part", bytes=len(data), sha256=hashlib.sha256(data).hexdigest(), etag=tag, matched=ok)
        received.append(ok)
        self.reply(200 if ok else 400, etag=tag)

def visit(url, step):
    with (out/(step + ".jsonl")).open("xb") as results, (out/(step + ".log")).open("xb") as log:
        p = sp.run([root/"choose", url, movie], timeout=240, stdout=results, stderr=log)
        return p.returncode == 0

def main():
    prep = sample.prepare(repo/sample.FILM, movie)
    with movie.open("rb") as f:
        digest = hashlib.file_digest(f,"sha256").hexdigest()
    assert digest == "cb9af987d2ebd50ea2a2d5218bbdfe61330947913eedb2fcc4e66370212f5bc1"
    log("source", prepared=prep, sha256=digest)
    with contextlib.ExitStack() as stack:
        for port in [18745, 18743, 8333]:
            host = stack.enter_context(http.server.ThreadingHTTPServer(("127.0.0.1", port), Peer))
            stack.callback(host.shutdown)
            threading.Thread(target=host.serve_forever, daemon=True).start()

        # A plain showPicker() button, in a normal Safari tab.
        browser = visit(plain + "/", "reference")

        e = stack.enter_context((out/"static.log").open("xb"))
        p = sp.Popen(["bun", kit/"serve.mjs", repo, site_root, app],
                     cwd=repo, stdin=sp.PIPE, stdout=sp.PIPE, stderr=e)
        try:
            assert p.stdout.readline().strip() == b"js", "see static.log"
            with contextlib.closing(http.client.HTTPConnection("127.0.0.1",18744,timeout=600)) as c:
                c.request("GET", "/", headers={"Accept":"text/html"})
                reply = c.getresponse()
                page = reply.read()
                log("index", status=reply.status, sha256=hashlib.sha256(page).hexdigest())
                disk = (site_root/"index.html").read_bytes()
                files = json.loads((site_root/".exact-build.json").read_bytes())["files"]
                release = hashlib.sha256(json.dumps(files, ensure_ascii=False, separators=(",", ":")).encode()).hexdigest()[:32]
                base = b'<base href="/">'
                assert disk.count(base) == 1
                served = disk.replace(base, f'<base href="/.exact/gen/{release}/">'.encode())
                assert reply.status == 200 and page == served
            exact = visit(site + "/", "app")
            log("visits", reference=browser, app=exact, delivered=received)
        finally:
            p.stdin.close()
            try: code = p.wait(timeout=30)
            except sp.TimeoutExpired:
                p.terminate()
                p.wait()
                raise
    log("result", reference=browser, app=exact, static_exit=code, requests=requests, parts=received)
    assert browser and exact and code == 0 and len(requests)==1 and received==[True]

if __name__=="__main__": main()
