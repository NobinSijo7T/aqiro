#!/usr/bin/env python3
"""Verify Windows PE32+ executable subsystem, embedded resources, and imports."""

import struct
import sys
from pathlib import Path

RT_NAMES = {
    3: "RT_ICON",
    14: "RT_GROUP_ICON",
    16: "RT_VERSION",
    24: "RT_MANIFEST",
}


def rva_to_offset(sections, rva):
    for virt_size, virt_addr, raw_size, raw_ptr in sections:
        span = max(virt_size, raw_size)
        if virt_addr <= rva < virt_addr + span:
            return raw_ptr + (rva - virt_addr)
    return None


def read_cstring(data, offset):
    end = data.find(b"\x00", offset)
    if end == -1:
        end = offset
    return data[offset:end].decode("ascii", errors="replace")


def parse_resource_dir(data, sections, rsrc_base_off, dir_off, depth=0):
    named_cnt, id_cnt = struct.unpack_from("<HH", data, dir_off + 12)
    entries = []
    pos = dir_off + 16
    for _ in range(named_cnt + id_cnt):
        name_or_id, offset_to_data = struct.unpack_from("<II", data, pos)
        pos += 8
        is_subdir = (offset_to_data & 0x80000000) != 0
        rel_off = offset_to_data & 0x7FFFFFFF
        if is_subdir:
            sub = parse_resource_dir(data, sections, rsrc_base_off, rsrc_base_off + rel_off, depth + 1)
            entries.append((name_or_id, sub))
        else:
            data_rva, data_size = struct.unpack_from("<II", data, rsrc_base_off + rel_off)
            raw_off = rva_to_offset(sections, data_rva)
            payload = data[raw_off : raw_off + data_size] if raw_off is not None else b""
            entries.append((name_or_id, payload))
    return entries


def flatten_leaves(node):
    if isinstance(node, bytes):
        return [node]
    out = []
    for _, child in node:
        out.extend(flatten_leaves(child))
    return out


def main():
    if len(sys.argv) != 2:
        print(f"Usage: {sys.argv[0]} <path-to-exe>", file=sys.stderr)
        sys.exit(2)

    exe_path = Path(sys.argv[1])
    data = exe_path.read_bytes()

    if data[:2] != b"MZ":
        raise SystemExit(f"ERROR: {exe_path} is not a valid MZ executable")

    e_lfanew = struct.unpack_from("<I", data, 0x3C)[0]
    if data[e_lfanew : e_lfanew + 4] != b"PE\x00\x00":
        raise SystemExit(f"ERROR: {exe_path} is missing PE signature")

    coff_off = e_lfanew + 4
    machine, num_sections, _, _, _, opt_hdr_size, _ = struct.unpack_from("<HHIIIHH", data, coff_off)
    if machine != 0x8664:
        raise SystemExit(f"ERROR: expected x86_64 machine (0x8664), got 0x{machine:04x}")

    opt_off = coff_off + 20
    magic = struct.unpack_from("<H", data, opt_off)[0]
    if magic != 0x20B:
        raise SystemExit(f"ERROR: expected PE32+ (0x20B), got 0x{magic:04x}")

    subsystem = struct.unpack_from("<H", data, opt_off + 68)[0]
    if subsystem != 2:
        raise SystemExit(f"ERROR: expected Windows GUI subsystem (2), got {subsystem}")
    print(f"OK: {exe_path} uses Windows GUI subsystem (Subsystem=2)")

    num_rva_and_sizes = struct.unpack_from("<I", data, opt_off + 108)[0]
    dd_off = opt_off + 112

    sec_off = opt_off + opt_hdr_size
    sections = []
    for i in range(num_sections):
        entry = sec_off + i * 40
        _, virt_size, virt_addr, raw_size, raw_ptr = struct.unpack_from("<8sIIII", data, entry)
        sections.append((virt_size, virt_addr, raw_size, raw_ptr))

    # Import Directory (index 1)
    if num_rva_and_sizes > 1:
        imp_rva, imp_size = struct.unpack_from("<II", data, dd_off + 8)
        if imp_rva and imp_size:
            imp_off = rva_to_offset(sections, imp_rva)
            dlls = []
            while imp_off is not None:
                orig_first_thunk, _, _, name_rva, first_thunk = struct.unpack_from("<IIIII", data, imp_off)
                if orig_first_thunk == 0 and name_rva == 0 and first_thunk == 0:
                    break
                name_off = rva_to_offset(sections, name_rva)
                if name_off is not None:
                    dlls.append(read_cstring(data, name_off))
                imp_off += 20
            print(f"OK: Imported DLLs ({len(dlls)}): {', '.join(dlls)}")
            for bad in ("VCRUNTIME140.dll", "VCRUNTIME140_1.dll", "MSVCP140.dll"):
                if any(d.lower() == bad.lower() for d in dlls):
                    raise SystemExit(f"ERROR: dynamic CRT dependency found: {bad}")

    # Resource Directory (index 2)
    if num_rva_and_sizes <= 2:
        raise SystemExit("ERROR: PE has no resource directory")
    rsrc_rva, rsrc_size = struct.unpack_from("<II", data, dd_off + 16)
    if rsrc_rva == 0 or rsrc_size == 0:
        raise SystemExit("ERROR: PE resource directory is empty (missing icon and manifest)")

    rsrc_off = rva_to_offset(sections, rsrc_rva)
    if rsrc_off is None:
        raise SystemExit("ERROR: could not locate .rsrc section")

    tree = parse_resource_dir(data, sections, rsrc_off, rsrc_off)
    found_types = {type_id: flatten_leaves(sub) for type_id, sub in tree}

    for req_id, req_name in RT_NAMES.items():
        leaves = found_types.get(req_id, [])
        if not leaves:
            raise SystemExit(f"ERROR: missing Windows resource {req_name} (type {req_id})")
        print(f"OK: Embedded {req_name} ({len(leaves)} resource entries)")

    manifest_bytes = b"\n".join(found_types[24])
    manifest_text = manifest_bytes.decode("utf-8", errors="replace")
    if 'level="asInvoker"' not in manifest_text:
        raise SystemExit('ERROR: embedded manifest does not specify level="asInvoker"')
    print('OK: Embedded manifest specifies requestedExecutionLevel level="asInvoker"')


if __name__ == "__main__":
    main()
