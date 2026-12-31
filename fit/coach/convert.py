# conv.py <fbx> <texprefix-dir> <out>: Rocketbox person -> out.body + out-{body,head,hair} pictures, bones named and rested as a T-pose
import bpy,sys,struct,glob,os,re
import numpy as np
from PIL import Image
fbx,tex,out=sys.argv[1:4]
bpy.ops.wm.read_factory_settings(use_empty=True); bpy.ops.import_scene.fbx(filepath=fbx)
A=[o for o in bpy.data.objects if o.type=='ARMATURE'][0]; M=[o for o in bpy.data.objects if o.type=='MESH'][0]
C=np.array([[1,0,0],[0,0,1],[0,-1,0]],float)   # z-up facing -y -> y-up facing +z
def P(v): return C@np.array(v[:3])
H={b.name.replace('Bip01 ',''):P(A.matrix_world@b.head_local) for b in A.data.bones}
par={b.name.replace('Bip01 ',''):(b.parent.name.replace('Bip01 ','') if b.parent else None) for b in A.data.bones}
J=[('Hips','Pelvis',None),('Spine','Spine','Hips'),('Spine1','Spine1','Spine'),('Spine2','Spine2','Spine1'),('Neck','Neck','Spine2'),('Head','Head','Neck')]
for s,S in (('R','Right'),('L','Left')):
    J+=[(S+'Shoulder',s+' Clavicle','Spine2'),(S+'Arm',s+' UpperArm',S+'Shoulder'),(S+'ForeArm',s+' Forearm',S+'Arm'),(S+'Hand',s+' Hand',S+'ForeArm')]
    for f,F in enumerate(('Thumb','Index','Middle','Ring','Pinky')):
        for k,x in enumerate(('','1','2')): J.append((f'{S}Hand{F}{k+1}',f'{s} Finger{f}{x}',f'{S}Hand{F}{k}' if k else S+'Hand'))
    J+=[(S+'UpLeg',s+' Thigh','Hips'),(S+'Leg',s+' Calf',S+'UpLeg'),(S+'Foot',s+' Foot',S+'Leg'),(S+'ToeBase',s+' Toe0',S+'Foot')]
names=[j[0] for j in J]; idx={n:i for i,n in enumerate(names)}; src={j[1]:j[0] for j in J}; hd=[H[j[1]] for j in J]
un=lambda v:v/np.linalg.norm(v)
def frame(u,b):
    b=un(b-u*np.dot(b,u)); return np.stack([u,b,np.cross(u,b)],1)
Q=[np.eye(3) for _ in J]
for S,sg in (('Right',-1.),('Left',1.)):
    a,f,h=(hd[idx[S+n]] for n in ('Arm','ForeArm','Hand')); u,l=un(f-a),un(h-f); bend=l-u*np.dot(l,u)
    T=frame(np.array([sg,0,0.]),np.array([0,0,1.]))
    Q[idx[S+'Arm']]=T@frame(u,bend).T
    Q[idx[S+'ForeArm']]=T@frame(l,-(u-l*np.dot(u,l))).T
    # the hand carries on from the forearm, its palm to the floor: across the knuckles is front to back
    ix,pk,md=(hd[idx[f'{S}Hand{n}1']] for n in ('Index','Pinky','Middle')); 
    qh=T@frame(un(md-h),ix-pk).T
    for n in names:
        if n.startswith(S+'Hand'): Q[idx[n]]=qh
    t,c,f=(hd[idx[S+n]] for n in ('UpLeg','Leg','Foot')); u,l=un(c-t),un(f-c); T=frame(np.array([0,-1.,0]),np.array([0,0,-1.]))
    Q[idx[S+'UpLeg']]=T@frame(u,np.array([0,0,-1.])).T; Q[idx[S+'Leg']]=T@frame(l,np.array([0,0,-1.])).T
rest=[]
for i,(n,b,p) in enumerate(J): rest.append(hd[i] if p is None else Q[idx[p]]@(hd[i]-hd[idx[p]]))
me=M.data; mw=np.array(M.matrix_world); uv=me.uv_layers[0].data; gn={g.index:g.name.replace('Bip01 ','') for g in M.vertex_groups}
def bone(n):
    while n not in src: n=par.get(n) or 'Pelvis'
    return idx[src[n]]
W=[]
for v in me.vertices:
    d={}
    for g in v.groups:
        if g.weight>0: b=bone(gn[g.group]); d[b]=d.get(b,0)+g.weight
    t=sorted(d.items(),key=lambda x:-x[1])[:4]; s=sum(x[1] for x in t); q=[int(round(255*x[1]/s)) for x in t]; q[0]+=255-sum(q)
    W.append(([x[0] for x in t]+[0]*4)[:4]+(q+[0]*4)[:4])
N3=C@np.linalg.inv(mw[:3,:3]).T
pos=[C@(mw@np.array([*v.co,1]))[:3] for v in me.vertices]
mats=[m.name for m in me.materials]; order=[next(i for i,m in enumerate(mats) if k in m) if any(k in m for m in mats) else -1 for k in ('body','head','opacity')]
V={}; vs=[]; tris=[[],[],[]]; me.calc_loop_triangles(); cn=me.corner_normals
for t in me.loop_triangles:
    m=order.index(t.material_index)
    for li,vi in zip(t.loops,t.vertices):
        n=un(N3@np.array(cn[li].vector)); w=uv[li].uv; k=(vi,round(w[0],5),round(w[1],5),*np.round(n,2))
        if k not in V: V[k]=len(vs); vs.append((*pos[vi],*n,w[0],1-w[1],W[vi]))
        tris[m].append(V[k])
print('joints',len(J),'verts',len(vs),'tris',[len(t)//3 for t in tris],'height',max(p[1] for p in pos),min(p[1] for p in pos))
u=np.array([[v[6],v[7]] for v in vs]); print('uv',u.min(0),u.max(0))
with open(out+'.body','wb') as f:
    f.write(b'SBD1'+struct.pack('<6I',len(J),len(vs),*[len(t) for t in tris],0))
    for i,(n,b,p) in enumerate(J):
        ib=np.hstack([Q[i],(-Q[i]@hd[i])[:,None]]); f.write(n.encode().ljust(20,b'\0')+struct.pack('<i3f12f',-1 if p is None else idx[p],*rest[i],*ib.flatten()))
    for v in vs: f.write(struct.pack('<8f8B',*v[:8],*v[8]))
    for t in tris: f.write(struct.pack(f'<{len(t)}H',*t))
for k in ('body','head','opacity'):
    g=glob.glob(f'{tex}/*_{k}_color.tga')
    if not g: continue
    im=Image.open(g[0]); print(k,im.size,im.mode)
    if k=='opacity': im.resize((512,512),Image.LANCZOS).save(out+'-hair.png',optimize=True)
    else: im.convert('RGB').resize((1024,1024),Image.LANCZOS).save(f'{out}-{k}.jpg',quality=88)
