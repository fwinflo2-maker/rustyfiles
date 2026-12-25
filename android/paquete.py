from zipfile import ZipFile,ZipInfo,ZIP_STORED
import struct,sys
from pathlib import Path
lib='lib/arm64-v8a/libcarpetas.so'
if len(sys.argv)==1:
    with ZipFile('build/base.apk') as src,ZipFile('build/app.apk','w') as out:
        for name in src.namelist()+['classes.dex',lib]:
            data=Path('build/'+lib).read_bytes() if name==lib else Path('build/dex/classes.dex').read_bytes() if name=='classes.dex' else src.read(name)
            info=ZipInfo(name)
            align=16384 if name==lib else 4
            pad=(-(out.fp.tell()+30+len(name.encode())+4))%align
            info.extra=struct.pack('<HH',0xcafe,pad)+bytes(pad)
            out.writestr(info,data)
else:
    with ZipFile(sys.argv[1]) as apk:
        assert apk.testzip() is None
        assert {lib,'classes.dex','AndroidManifest.xml','assets/NOTICE'}<=set(apk.namelist())
        for i in apk.infolist():
            apk.fp.seek(i.header_offset+26)
            n,e=struct.unpack('<HH',apk.fp.read(4))
            pos=i.header_offset+30+n+e
            print(i.filename,i.file_size,pos)
            if i.compress_type==ZIP_STORED:assert pos%4==0
            if i.filename==lib:assert pos%16384==0 and i.compress_type==ZIP_STORED and apk.read(i)==Path('build/'+lib).read_bytes()
