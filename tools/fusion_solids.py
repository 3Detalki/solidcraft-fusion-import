#!/usr/bin/env python3
"""python3 -I tools/fusion_solids.py FILE.f3d

Walks every solid blob (.smb, .smbh) of a Fusion file with the tag table of
docs/inventor/FORMAT.md section 6, integers and references 8 bytes wide when its text says
`ASM BinaryFile8` and 4 otherwise, and says whether each ends exactly at its end marker (docs/fusion/FORMAT.md "The solids")."""
import sys, zipfile, struct, collections
def walk(b, wide):
    assert b[:14]==b'ASM BinaryFile', b[:16]
    n=8 if wide else 4
    head=struct.unpack_from('<4'+('q' if wide else 'i'), b, 15)
    p=15+4*n; names=collections.Counter(); tags=collections.Counter(); name=[]; texts=[]; nums=[]
    order=[]
    while p<len(b):
        t=b[p]; p+=1; tags[t]+=1
        if t==0x04 or t==0x0c or t==0x15: p+=n
        elif t==0x06:
            if len(nums)<3 and not order: nums.append(struct.unpack_from('<d',b,p)[0])
            p+=8
        elif t==0x07:
            l=b[p]; 
            if len(texts)<3: texts.append(b[p+1:p+1+l].decode('latin1'))
            p+=1+l
        elif t==0x08: l=struct.unpack_from('<H',b,p)[0]; p+=2+l
        elif t==0x12: l=struct.unpack_from('<I',b,p)[0]; p+=4+l
        elif t in (0x0a,0x0b,0x0f,0x10): pass
        elif t==0x11: pass
        elif t==0x0e: l=b[p]; name.append(b[p+1:p+1+l].decode('latin1')); p+=1+l
        elif t==0x0d:
            l=b[p]; name.append(b[p+1:p+1+l].decode('latin1')); p+=1+l
            full='-'.join(name); name=[]; names[full]+=1; order.append(full)
            if full.startswith('End-of-') and full.endswith('-data'): return head,texts,nums,names,tags,len(b)-p,None
        elif t in (0x13,0x14): p+=24
        elif t==0x16: p+=16
        elif t==0x17: p+=8
        else: return head,texts,nums,names,tags,len(b)-p,'unknown tag %02x at %d after %s'%(t,p-1,order[-3:])
    return head,texts,nums,names,tags,0,'ran off the end'
z=zipfile.ZipFile(sys.argv[1]); ok=bad=0; allnames=collections.Counter(); alltags=collections.Counter()
for i in z.infolist():
    if not i.filename.endswith(('.smb','.smbh')): continue
    b=z.read(i); head,texts,nums,names,tags,left,err=walk(b, b[14:15]==b'8')
    allnames.update(names); alltags.update(tags)
    if err: bad+=1; print('BAD',i.filename[-45:],err)
    else: ok+=1
    if ok+bad<=2 or err: print(i.filename[-45:],len(b),'head',head,texts,nums,'left after end',left, 'body',names['body'],'face',names['face'])
print('parsed to the end marker:',ok,'failed:',bad)
print('tags',{ '%02x'%k:v for k,v in sorted(alltags.items())})
print('names',allnames.most_common(60))
