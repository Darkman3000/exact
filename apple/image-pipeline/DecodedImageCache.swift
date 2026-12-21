protocol DecodedBitmap {
  var bytes: Int { get }
}

final class DecodedImageCache<Key: Hashable, Image: DecodedBitmap> {
  // The dictionary owns the entries. Reordering a hit never scans other images.
  final class Entry {
    let key: Key
    let image: Image
    unowned var older: Entry?
    unowned var newer: Entry?

    init(_ key: Key, _ image: Image) {
      self.key = key
      self.image = image
    }
  }

  private(set) var entries: [Key: Entry] = [:]
  private(set) var oldest, newest: Entry?
  private(set) var bytes = 0
  var limit: Int

  init(limit: Int) { self.limit = limit }

  private func unlink(_ entry: Entry) {
    let (older, newer) = (entry.older, entry.newer)
    if let older { older.newer = newer } else { oldest = newer }
    if let newer { newer.older = older } else { newest = older }
    (entry.older, entry.newer) = (nil, nil)
  }

  private func append(_ entry: Entry) {
    (entry.older, entry.newer) = (newest, nil)
    newest?.newer = entry
    newest = entry
    if oldest == nil { oldest = entry }
  }

  func cachedImage(_ key: Key) -> Image? {
    guard let entry = entries[key] else { return nil }
    if entry !== newest {
      unlink(entry)
      append(entry)
    }
    return entry.image
  }

  private func evict(_ entry: Entry) {
    unlink(entry)
    entries.removeValue(forKey: entry.key)
    bytes -= entry.image.bytes
  }

  func insert(_ img: Image, _ key: Key) {
    if let old = entries[key] { evict(old) }
    let bytes = img.bytes
    guard bytes <= limit else { return }
    while self.bytes > limit - bytes, let oldest { evict(oldest) }
    let entry = Entry(key, img)
    entries[key] = entry
    append(entry)
    self.bytes += bytes
  }

  func trim(to cap: Int) {
    while bytes > cap, let oldest { evict(oldest) }
    if entries.capacity > max(64, entries.count * 4) {
      var compact = [Key: Entry](minimumCapacity: entries.count)
      for (key, value) in entries { compact[key] = value }
      entries = compact
    }
  }
}
