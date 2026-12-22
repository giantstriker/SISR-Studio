"""Generate the four SISR Studio library cards using the project's own brand mark."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont, ImageFilter
import math
out=Path(__file__).resolve().parents[2]/'assets'
def make(name,w,h):
    im=Image.new('RGBA',(w,h))
    d=ImageDraw.Draw(im)
    if name!='logo':
        portrait=h>w
        x,y=(w*.52,h*.65) if portrait else (w*.725,h*.49)
        r=min(w*.29,h*.37) if portrait else h*.43
        d.rectangle((0,0,w,h),'#060d1b')
        for i in range(600,0,-1):
            t=i/600
            b=(1-t)**2
            a=r*3.3*t
            d.ellipse((x-a,y-a,x+a,y+a),fill=(6+int(5*b),13+int(99*b),27+int(159*b)))
        for j in range(-20,21):
            t=j/20
            points=[]
            for k in range(-2,w+5,4):
                u=(k-x)/r
                m=y+r*(.32*math.sin(u*2.6)+.36*math.sin(u*1.2)+t*(.55+.35*math.cos(u*2.7)))
                points.append((k,m))
            d.line(points,fill=(12,52+j+int(30*math.sin(j*.25)),105+j+int(60*math.sin(j*.25))),width=max(1,int(h/520)))
        for radius in [1.04,1.26,1.37]:
            a=r*radius
            d.ellipse((x-a,y-a,x+a,y+a),outline='#245378',width=1)
        for j in range(120):
            theta=math.pi*j/60
            def point(s):return (x+s*r*math.cos(theta),y+s*r*math.sin(theta))
            d.line((point(1.13),point(1.22 if j%5==0 else 1.16)),fill='#60cdfa' if j%5==0 else '#3978a0',width=2)
        for radius,c in [(1,'#52d4ff'),(.99,'#132a49'),(.96,'#081427'),(.87,'#193c5a'),(.86,'#0c1f38')]:
            a=r*radius
            d.ellipse((x-a,y-a,x+a,y+a),fill=c)
        for j in range(4):
            a=r*.935
            d.arc((x-a,y-a,x+a,y+a),start=45+j*90+2,end=45+j*90+88,fill='#33d6ff' if j==3 else '#246692',width=max(2,int(.047*r)))
        for j in range(1,18):
            a=r*.047*j
            d.ellipse((x-a,y-a,x+a,y+a),outline='#153454')
        d.line((x-r*.84,y,x+r*.84,y),'#356087',2)
        d.line((x,y-r*.84,x,y+r*.84),'#356087',2)
        x+=.23*r
        y-=.22*r
        for i in range(200,0,-1):
            t=i/200
            a=r*.48*t
            b=math.exp(-((t-.95)*28)**2)
            d.ellipse((x-a,y-a,x+a,y+a),fill=(int(10+76*b+18*(1-t)),int(24+175*b+44*(1-t)),int(49+191*b+55*(1-t))))
        for j in range(-3,4):
            for k in range(-3,4):
                if j*j+k*k<=10:
                    a=.064*r
                    px,py=x+j*a,y+k*a
                    d.ellipse((px-2,py-2,px+2,py+2),fill='#609dc0')
        if name=='hero':
            im.convert('RGB').save(out/'steam-hero.png')
            return
    portrait=h>w
    size=int(w*.285 if portrait else w*(.31 if name=='logo' else .157))
    font=ImageFont.truetype('C:/Windows/Fonts/ariblk.ttf',size)
    left=int(w*.074)
    top=int(h*(.09 if portrait else .22))
    if name=='logo':top=25
    d.text((left,top),'SISR',font=font,fill='#f2f8ff',anchor='lt',stroke_width=1)
    span=font.getlength('SISR')
    small=ImageFont.truetype('C:/Windows/Fonts/segoeuib.ttf',int(size*.30))
    line=top+int(size*.865)
    for i,c in enumerate("STUDIO"):
        d.text((left+span*(i+.43)/6,line),c,font=small,fill='#51d9ff',anchor='mt')
    if name=='logo':
        im=im.crop(im.getbbox())
    else:im=im.convert('RGB')
    im.save(out/('steam-'+name+'.png'))
for spec in [('wide',920,430),('portrait',600,900),('hero',1920,620),('logo',1280,600)]:make(*spec)
