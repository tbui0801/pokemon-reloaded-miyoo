"""Key script for play.sh: press through the intro, then walk at random, open menus and save. monkey.py seed start_ms end_ms"""
import random,sys
seed,a,b=map(int,sys.argv[1:]); r=random.Random(seed); k=[]
for i in range(43): k+=[(9000+i*900,32,120),(9450+i*900,13,120)]
t=48000
while t<a: k.append((t,32,80)); t+=330
while t<b:
    x=r.random()
    if x<.55: h=r.choice([300,700,1500]); k.append((t,r.choice([273,274,275,276]),h)); t+=h+100
    elif x<.85: k.append((t,32,80)); t+=330
    elif x<.93: k.append((t,306,80)); t+=300
    elif x<.96: k.append((t,r.choice([13,305,8]),100)); t+=900
    else: k+=[(t,27,500),(t+150,13,120)]; t+=900
print(','.join('%d:%d:%d'%e for e in k))
