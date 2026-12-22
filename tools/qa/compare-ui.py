from pathlib import Path
from PIL import Image,ImageChops,ImageStat
import csv
qa=Path(__file__).resolve().parents[2]/'verification'
data=[]
for ref in sorted((qa/'reference').glob('*.png')):
 if ref.stem.startswith("editor-"): continue  # Steam now owns the advanced pages.
 # Always compare the current access capture, even if a stale render remains.
 p=(qa/'rendered')/('gamepad-access.png' if ref.stem=='hidhide' else ref.name)
 if not p.exists():
  raise FileNotFoundError(p)
 a,b=[Image.open(f).convert('RGB') for f in (ref,p)]
 raw=[str(a.size),str(b.size)]
 rect=(0,0,b.width,b.height)
 if a.size!=b.size:
  name=ref.stem
  # Original WPF controls were captured separately; locate the corresponding visible region without scaling.
  width,height=a.size
  if name.startswith("group-") or name=="binding-settings":
   rect=(b.width-width,97,b.width,97+min(height,b.height-126))
   b=b.crop(rect); a=a.crop((0,0,width,b.height))
  else:
   x,y=(b.width-width)//2,(b.height-height)//2
   if name in ("set-list","set-menu"): x,y=524,85
   elif name=="set-switch": x,y=980,523
   rect=(x,y,x+width,y+height)
   b=b.crop(rect)
 if a.size!=b.size:
  data.append([p.name,str(a.size),str(b.size),None,None,*raw,str(rect),False]);continue
 delta=ImageChops.difference(a,b)
 hist=delta.convert("L").histogram()
 data.append([p.name,str(a.size),str(b.size),round(sum(ImageStat.Stat(delta).mean)/3,3),round(sum(hist[21:])*100/sum(hist),2),*raw,str(rect),delta.getbbox() is None])
print('Matching capture regions',len(data),sum(v[3]!=None for v in data))
print('highest MAD',sorted(((v[3],v[0]) for v in data if v[3]!=None),reverse=True)[:15])
print([v[:3] for v in data if v[3]==None][:8])
print('full and partial',sum(v[5]==v[6] for v in data),sum(v[5]!=v[6] for v in data),'exact matches',sum(v[-1] for v in data))
assert len(data)==46 and not any(x[3] is None for x in data)
out=qa/'rust';out.mkdir(exist_ok=True)
with (out/'UI.csv').open('w',newline='',encoding='utf-8-sig') as f:
 w=csv.writer(f);w.writerow(['page','reference_region','rust_region','mean_absolute_channel_error_0_255','pixels_luma_delta_above_20_percent','reference_raw','rust_raw','rust_crop_xyxy','equal_pixels']);w.writerows(data)
