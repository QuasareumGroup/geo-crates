import numpy as np, rasterio, sys
from rasterio.io import MemoryFile
from rasterio.shutil import copy as rcopy
from rasterio.transform import from_origin
out=sys.argv[1]
H,W=200,300
a=(np.arange(H*W).reshape(H,W)%65521).astype('uint16')
a[0:64,192:256]=0  # one fully empty tile -> sparse tile (SPARSE_OK)
prof=dict(driver='GTiff',height=H,width=W,count=1,dtype='uint16',crs='EPSG:32630',transform=from_origin(600000,5000040,10,10))
with MemoryFile() as m:
    with m.open(**prof) as d: d.write(a,1)
    with m.open() as s: rcopy(s, f'{out}/u16_gray.tif', driver='COG', BLOCKSIZE=64, COMPRESS='DEFLATE', PREDICTOR='2', OVERVIEWS='AUTO', OVERVIEW_RESAMPLING='NEAREST', SPARSE_OK=True)
rgb=np.stack([(np.arange(H*W).reshape(H,W)*k%251).astype('uint8') for k in (1,3,7)])
prof2=dict(driver='GTiff',height=H,width=W,count=3,dtype='uint8',crs='EPSG:4326',transform=from_origin(-0.6,44.6,0.0001,0.0001))
with MemoryFile() as m:
    with m.open(**prof2) as d: d.write(rgb)
    with m.open() as s: rcopy(s, f'{out}/u8_rgb.tif', driver='COG', BLOCKSIZE=64, COMPRESS='DEFLATE', OVERVIEWS='NONE', INTERLEAVE='PIXEL')
f=np.linspace(-1,1,H*W,dtype='float32').reshape(H,W)
prof3=dict(driver='GTiff',height=H,width=W,count=1,dtype='float32',crs='EPSG:2154',transform=from_origin(400000,6500000,20,20),nodata=-9999)
with MemoryFile() as m:
    with m.open(**prof3) as d: d.write(f,1)
    with m.open() as s: rcopy(s, f'{out}/f32.tif', driver='COG', BLOCKSIZE=128, COMPRESS='LZW', PREDICTOR='3', OVERVIEWS='NONE')
for n in ['u16_gray','u8_rgb','f32']:
    with rasterio.open(f'{out}/{n}.tif') as s: print(n, s.profile['blockxsize'], s.compression, s.overviews(1), s.interleaving, s.crs)
