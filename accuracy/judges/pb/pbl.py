"""pbl.py <file.pbl>: the source entries of a PowerBuilder library, as {name: text}"""
import struct, sys

def read(path):
    data = open(path, "rb").read()
    uni = data[4:6] == b"P\x00"
    out = {}
    for at in range(0, len(data) - 32, 512):
        if data[at:at + 4] != b"NOD*":
            continue
        count = struct.unpack_from("<H", data, at + 20)[0]
        p = at + 32
        for _ in range(count):
            if data[p:p + 4] != b"ENT*":
                break
            q = p + (12 if uni else 8)
            first, size, _stamp, comment, name_len = struct.unpack_from("<IIIHH", data, q)
            raw = data[q + 16:q + 16 + name_len]
            name = raw.decode("utf-16-le" if uni else "latin-1").rstrip("\x00")
            p = q + 16 + name_len
            if not name.lower().rsplit(".", 1)[-1].startswith("sr"):
                continue
            chunks, block, seen = [], first, 0
            while block and seen < size + 1024:
                if data[block:block + 4] != b"DAT*":
                    break
                nxt, n = struct.unpack_from("<IH", data, block + 4)
                chunks.append(data[block + 10:block + 10 + n])
                seen += n
                block = nxt
            # the object's comment comes first, in characters
            body = b"".join(chunks)[:size][comment * (2 if uni else 1):]
            out[name] = (body, comment, size)
    return out, uni

if __name__ == "__main__":
    objs, uni = read(sys.argv[1])
    print(len(objs), "source entries, unicode" if uni else "source entries, ansi")
    for name, (body, comment, size) in list(objs.items())[:3]:
        print(name, len(body), size, comment, body[:80])
