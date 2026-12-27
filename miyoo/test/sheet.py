"""Tile dumped PPM frames into one PNG: sheet.py out.png frame.ppm..."""
import struct, sys, zlib
def load(p):
    b=open(p,'rb').read(); h=b.split(b'\n',1)[0].split(); return int(h[1]),int(h[2]),b[b.index(b'\n')+1:]
fs=[load(p) for p in sys.argv[2:]]; C=min(4,len(fs)); W=max(f[0] for f in fs); H=max(f[1] for f in fs); R=-(-len(fs)//C)
out=bytearray(W*C*H*R*3)
for i,(w,h,d) in enumerate(fs):
    ox,oy=i%C*W,i//C*H
    for y in range(h):
        o=((oy+y)*W*C+ox)*3; out[o:o+w*3]=d[y*w*3:(y+1)*w*3]
raw=b''.join(b'\0'+out[y*W*C*3:(y+1)*W*C*3] for y in range(H*R))
ch=lambda t,d: struct.pack('>I',len(d))+t+d+struct.pack('>I',zlib.crc32(t+d))
open(sys.argv[1],'wb').write(b'\x89PNG\r\n\x1a\n'+ch(b'IHDR',struct.pack('>IIBBBBB',W*C,H*R,8,2,0,0,0))+ch(b'IDAT',zlib.compress(raw,6))+ch(b'IEND',b''))
print(W,H,len(fs))
