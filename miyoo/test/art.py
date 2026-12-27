#!/usr/bin/env python3
"""art.py frame.ppm: make ../app/icon.png (74x74) and ../app/boxart.png (250 wide) from a 640x480 title screen picture."""
import sys, struct, zlib, os; A=os.path.join(os.path.dirname(os.path.abspath(__file__)),"..","app")
def ppm(p):
    d=open(p,'rb').read()
    f=[];i=0
    while len(f)<4:
        j=i
        while d[j:j+1] not in b' \n\t': j+=1
        f.append(d[i:j]); i=j+1
    return int(f[1]),int(f[2]),d[i:]
def crop(img,x0,y0,w,h,tw,th):
    W,H,d=img; out=bytearray()
    for y in range(th):
        ya,yb=y0+y*h//th, max(y0+(y+1)*h//th, y0+y*h//th+1)
        for x in range(tw):
            xa,xb=x0+x*w//tw, max(x0+(x+1)*w//tw, x0+x*w//tw+1)
            s=[0,0,0]; n=(yb-ya)*(xb-xa)
            for yy in range(ya,yb):
                for xx in range(xa,xb):
                    o=(yy*W+xx)*3
                    for c in range(3): s[c]+=d[o+c]
            out+=bytes(v//n for v in s)
    return tw,th,bytes(out)
def png(p,img):
    w,h,d=img; c=lambda t,b: struct.pack('>I',len(b))+t+b+struct.pack('>I',zlib.crc32(t+b))
    raw=b''.join(b'\0'+d[y*w*3:(y+1)*w*3] for y in range(h))
    open(p,'wb').write(b'\x89PNG\r\n\x1a\n'+c(b'IHDR',struct.pack('>IIBBBBB',w,h,8,2,0,0,0))+c(b'IDAT',zlib.compress(raw,9))+c(b'IEND',b''))
im=ppm(sys.argv[1])
png(A+'/boxart.png',crop(im,0,60,640,360,250,141))
png(A+'/icon.png',crop(im,*map(int,(sys.argv[2:6] or [140,60,148,148])),74,74))

