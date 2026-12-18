"""A small reader of SCIP indexes (protobuf), enough for documents, occurrences and symbols."""


def varint(b, i):
    shift = n = 0
    while True:
        c = b[i]
        i += 1
        n |= (c & 0x7F) << shift
        if c < 0x80:
            return n, i
        shift += 7


def fields(b):
    """(field number, wire type, value) of one message"""
    i, end = 0, len(b)
    while i < end:
        key, i = varint(b, i)
        num, wt = key >> 3, key & 7
        if wt == 0:
            v, i = varint(b, i)
        elif wt == 2:
            ln, i = varint(b, i)
            v = b[i:i + ln]
            i += ln
        elif wt == 1:
            v = b[i:i + 8]
            i += 8
        elif wt == 5:
            v = b[i:i + 4]
            i += 4
        else:
            raise ValueError(f"wire type {wt}")
        yield num, wt, v


def packed(v):
    out, i = [], 0
    while i < len(v):
        n, i = varint(v, i)
        out.append(n - (1 << 32) if n >= (1 << 31) else n)
    return out


def occurrence(b):
    o = {"range": [], "symbol": "", "roles": 0, "enclosing": []}
    for num, wt, v in fields(b):
        if num == 1:
            o["range"] += packed(v) if wt == 2 else [v]
        elif num == 2:
            o["symbol"] = v.decode()
        elif num == 3:
            o["roles"] = v
        elif num == 7:
            o["enclosing"] += packed(v) if wt == 2 else [v]
    return o


def symbol_info(b):
    s = {"symbol": "", "kind": 0, "display": "", "enclosing": "", "relations": []}
    for num, wt, v in fields(b):
        if num == 1:
            s["symbol"] = v.decode()
        elif num == 5:
            s["kind"] = v
        elif num == 6:
            s["display"] = v.decode()
        elif num == 8:
            s["enclosing"] = v.decode()
        elif num == 4:
            r = {"symbol": "", "impl": False, "ref": False, "def": False}
            for n2, _, v2 in fields(v):
                if n2 == 1:
                    r["symbol"] = v2.decode()
                elif n2 == 3:
                    r["impl"] = bool(v2)
                elif n2 == 2:
                    r["ref"] = bool(v2)
                elif n2 == 5:
                    r["def"] = bool(v2)
            s["relations"].append(r)
    return s


def documents(data):
    for num, _, v in fields(data):
        if num != 2:
            continue
        doc = {"path": "", "occurrences": [], "symbols": []}
        for n2, _, v2 in fields(v):
            if n2 == 1:
                doc["path"] = v2.decode()
            elif n2 == 2:
                doc["occurrences"].append(occurrence(v2))
            elif n2 == 3:
                doc["symbols"].append(symbol_info(v2))
        yield doc
