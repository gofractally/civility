"""Exercise the actual dynamic library with a packed UTF-8 span. No message logging."""
from pathlib import Path
from ctypes import CDLL, POINTER, c_void_p, c_char_p, c_size_t, c_uint8, c_int32
import tempfile

root=Path(__file__).resolve().parents[2]/'models'
lib=CDLL(str(root/'libcivility.dylib'))
lib.civility_load.restype=c_void_p
lib.civility_load.argtypes=[c_char_p]
lib.civility_scan.argtypes=[c_void_p,c_char_p,c_size_t,POINTER(c_uint8)]
lib.civility_scan.restype=c_int32
lib.civility_release.argtypes=[c_void_p]
lib.civility_release.restype=None
with tempfile.TemporaryDirectory() as folder:
    assert not lib.civility_load(folder.encode())
state=lib.civility_load(str(root).encode())
assert state
try:
    def scan(data,valid=True):
        output=(8*c_uint8)()
        ok=lib.civility_scan(state,data,len(data),output)
        assert ok==int(valid)
        return list(output)
    assert max(scan(b'Hello there!'))<50
    assert scan(b'You are an awful idiot.')[1]>180
    assert scan(b'Please review these changes. '*35+b'You are an awful idiot.')[1]>120
    for invalid in [b'',b'\xff',b'a'*16385,b'   ']:
        assert not any(scan(invalid,False))
    assert max(scan('Café, mañana.'.encode()))<100
finally:
    lib.civility_release(state)
print("PASS missing models, UTF-8 C ABI, valid and invalid inputs, multi-window tail and release")
