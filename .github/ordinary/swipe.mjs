// Check the exact package from the reporter's tool. Never execute it here.
import assert from 'node:assert/strict';
import { createHash, createPublicKey, verify } from 'node:crypto';
import { realpathSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';

const name='agent-device', version='0.22.7', pin='4c550c60ce7b0e85246c2bfa13a1cd566022ac19';
const host='https://registry.npmjs.org';
const hash=(which,b,how='hex')=>createHash(which).update(b).digest(how);
const save=(file,x)=>writeFileSync(file,JSON.stringify(x,null,2),{flag:'wx'});
async function get(path, limit=4*1024**2) {
  assert.match(path,/^\/(?:agent-device\/|-\/npm\/v1\/)[\w./@%+-]+$/);
  const r=await fetch(host+path,{redirect:'error',signal:AbortSignal.timeout(90000)});
  assert.equal(r.status,200);
  let count=0;
  const blocks=[];
  for await (const b of r.body) {
    count+=b.byteLength;
    assert.ok(count<=limit);
    blocks.push(b);
  }
  return Buffer.concat(blocks,count);
}
const json=async path=>JSON.parse((await get(path)).toString());
const v=await json('/'+name+'/'+version);
save('metadata.json',v);
assert.equal(v.name,name);
assert.equal(v.version,version);
if(v.gitHead) assert.equal(v.gitHead,pin);
assert.deepEqual(v.dependencies??{},{});
const tar='/'+name+'/-/'+name+'-'+version+'.tgz';
assert.equal(v.dist.tarball,host+tar);
const file=await get(tar,64*1024**2);
const integrity='sha512-'+hash('sha512',file,'base64');
const sha1=hash('sha1',file);
save('tar.json',{bytes:file.length,sha1,integrity,sha256:hash('sha256',file)});
assert.equal(sha1,'762ebf6976ccdc439515aa1324f3648df8759ea3');
assert.equal(v.dist.shasum,sha1);
assert.equal(v.dist.integrity,integrity);
assert.ok(integrity.startsWith('sha512-bA5bgCKuXwygy') && integrity.endsWith('4pWIbQcQcAUzQ=='));
const registry=await json('/-/npm/v1/keys');
const verified=v.dist.signatures.filter(({keyid,sig})=>{
  const found=registry.keys.find(x=>x.keyid===keyid);
  if(!found) return false;
  assert.equal(found.scheme,'ecdsa-sha2-nistp256');
  const key=createPublicKey({key:Buffer.from(found.key,'base64'),format:'der',type:'spki'});
  return verify('sha256',Buffer.from(name+'@'+version+':'+integrity),key,Buffer.from(sig,'base64'));
});
assert.ok(verified.length);
const path='/-/npm/v1/attestations/'+name+'@'+version;
assert.ok([host+path,host+path.replace('@','%40')].includes(v.dist.attestations.url));
const raw=await json(path);
save('attestations.json',raw);
const selected=raw.attestations.filter(a=>a.predicateType==='https://slsa.dev/provenance/v1');
assert.equal(selected.length,1);
const {bundle}=selected[0];
const sigstore=createRequire(realpathSync(process.argv[2]))('sigstore');
const ref='refs/tags/v'+version;
const repo='https://github.com/callstack/agent-device';
const identity=repo+'/.github/workflows/release.yml@'+ref;
const escape=s=>s.replace(/[\\^$.*+?()[\]{}|]/g,'\\$&');
await sigstore.verify(bundle,{
  certificateIssuer:'https://token.actions.githubusercontent.com',
  certificateIdentityURI:'^'+escape(identity)+'$',
});
assert.equal(bundle.dsseEnvelope.payloadType,'application/vnd.in-toto+json');
const stated=JSON.parse(Buffer.from(bundle.dsseEnvelope.payload,'base64').toString());
assert.equal(stated.predicateType,selected[0].predicateType);
assert.deepEqual(stated.subject,[{name:'pkg:npm/'+name+'@'+version,digest:{sha512:hash('sha512',file)}}]);
const {buildDefinition,runDetails}=stated.predicate;
assert.deepEqual(buildDefinition.externalParameters.workflow,{repository:repo,ref,path:'.github/workflows/release.yml'});
assert.ok(buildDefinition.resolvedDependencies.some(x=>x.uri==='git+'+repo+'@'+ref&&x.digest.gitCommit===pin));
assert.equal(runDetails.metadata.invocationId,repo+'/actions/runs/50384932452/attempts/1');
const entries=bundle.verificationMaterial.tlogEntries;
assert.ok(entries.some(x=>String(x.logIndex)==='4472263937'));
save('verified.json',{pin,identity,run:runDetails.metadata.invocationId,verified,integrity,
  entries:entries.map(e=>e.logIndex)});
