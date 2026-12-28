import sys
from PIL import Image
out,cols,*f=sys.argv[1:]; cols=int(cols); ims=[Image.open(x).convert('RGB') for x in f]; w=1900//cols; h=w*ims[0].height//ims[0].width
o=Image.new('RGB',(w*cols,h*((len(ims)+cols-1)//cols)))
for i,m in enumerate(ims): o.paste(m.resize((w,h),Image.LANCZOS),(i%cols*w,i//cols*h))
o.save(out)
