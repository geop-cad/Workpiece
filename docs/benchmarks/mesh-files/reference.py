import json, sys, resource, warnings, logging, os
resource.setrlimit(resource.RLIMIT_AS, (3_000_000_000, 3_000_000_000))
warnings.filterwarnings("ignore"); logging.disable(logging.CRITICAL)
import trimesh, numpy as np
f=sys.argv[1]; r={"file":f}
try:
    if f.lower().endswith((".glb",".gltf")):
        s=trimesh.load(f, force="scene", process=False)
        m=s.to_geometry() if hasattr(s,"to_geometry") else s.dump(concatenate=True)
    else:
        m=trimesh.load(f, force="mesh", process=False, maintain_order=True)
    if not hasattr(m,"faces") or len(m.faces)==0: r["error"]="no faces"
    else:
        P=np.asarray(m.vertices,float); F=np.asarray(m.faces)
        a,b,c=P[F[:,0]],P[F[:,1]],P[F[:,2]]
        r.update(triangles=int(len(F)), area=float(np.linalg.norm(np.cross(b-a,c-a),axis=1).sum()/2), volume=float(np.einsum('ij,ij->i',a,np.cross(b,c)).sum()/6), low=P[F.ravel()].min(0).tolist(), high=P[F.ravel()].max(0).tolist())
        if len(F) < 400000:
            mm=m.copy(); mm.merge_vertices(); r["watertight"]=bool(mm.is_watertight)
except MemoryError: r["error"]="memory"
except Exception as e: r["error"]=type(e).__name__+": "+str(e)[:120]
print(json.dumps(r))
