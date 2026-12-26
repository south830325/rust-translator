"""確認 exe 裡嵌入的圖示就是 src-tauri/icons/icon.ico：python scripts/check-icons.py a.exe b.exe"""
import struct, sys
from pathlib import Path
import pefile

sys.stdout.reconfigure(encoding="utf-8")
ico = (Path(__file__).resolve().parent.parent / "src-tauri/icons/icon.ico").read_bytes()
count = struct.unpack_from("<H", ico, 4)[0]
want = set()
for i in range(count):
    size, off = struct.unpack_from("<II", ico, 6 + 16 * i + 8)
    want.add(ico[off:off + size])
bad = False
for exe in sys.argv[1:]:
    pe = pefile.PE(exe, fast_load=True)
    pe.parse_data_directories([pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_RESOURCE"]])
    have = [pe.get_data(e.directory.entries[0].data.struct.OffsetToData, e.directory.entries[0].data.struct.Size)
            for t in pe.DIRECTORY_ENTRY_RESOURCE.entries if t.id == 3 for e in t.directory.entries]
    ok = sum(any(h.startswith(w) for h in have) for w in want)
    print(f"{Path(exe).name}: 新圖示 {ok}/{count} 個尺寸")
    bad |= ok < count
sys.exit(bad)
