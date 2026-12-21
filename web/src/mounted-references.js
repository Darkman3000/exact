const refNames=['aria-controls','aria-describedby','aria-labelledby','aria-activedescendant','popovertarget','commandfor','data-transformdragfor'];
const refAttrs=refNames.map(name=>'data-exact-ref-'+name);
const refSelector=refAttrs.map(name=>'['+name+']').join(',');

// Covered visits keep their own fields. Unscoped commands and public IDs
// belong to a single live mount, even if Back still owns hidden copies.
function liveTargets(nodes){
  return new Set([...nodes].filter(node=>!node.closest('[data-route-top="false"][inert],[data-route-pane=""][inert]')));
}
// Repeated expressions carry the evaluated id. Only the physical DOM
// spelling is scoped. A later binding update can change the public name.
function mountedRow(node,row){
  const next=row.focus;
  if(!next||next[0])return next;
  const id=row.attrs.id,previous=focusRows.get(node);
  if(previous&&previous[0]===id&&previous[1]===next[1])return previous;
  scopedIds.delete(node);
  node.id=id?id+'@'+encodeURIComponent(row.key):'';
  return [id,next[1]];
}
function mountedTarget(id,key){
  const group=focusTargets.get(id);
  if(!group||!r.isConnected)return;
  const own=focusRowTargets(group.rows,key);
  const targets=liveTargets(own??group.nodes);
  if(targets.size!==1)return;
  const node=targets.values().next().value;
  // A missing sibling's control must not pick another copy in this
  // repeat. A single destination outside the repeat is still shared.
  const path=focusRows.get(node)?.[1];
  if(!own&&path&&key?.startsWith('[')&&path.startsWith('[')){
    const from=JSON.parse(key),to=JSON.parse(path);
    if(from.some(([site,value],i)=>to[i]?.[0]===site&&to[i][1]!==value))return;
  }
  if(r.getRootNode().getElementById(node.id)===node)return node;
}
function mountedDialog(id,key){
  refreshFocusRecords(focusObserver.takeRecords());
  const node=mountedTarget(id,key);
  if(node instanceof HTMLDialogElement&&!node._retired&&!node.closest('[inert],[hidden],[aria-hidden=true]'))return node;
}
function openMountedDialog(id,key){
  const node=mountedDialog(id,key);
  if(node&&!node.open&&!node.matches(':popover-open'))node.showModal();
}
function queueMountedClose(id,key,source){
  const node=mountedDialog(id,key);
  // Let the transaction roll back pending writes from an ineligible
  // control. A command with no issuing control can still miss its target.
  if(source){
    const owner=source.closest?.('dialog');
    // An enabled button may wrap a decorative, aria-hidden glyph.
    const control=source.closest?.('button,[role=button]')??source;
    if(owner&&owner!==node||!r.contains(source)||source.closest?.('[inert],[hidden],:disabled,[aria-disabled=true]')||control.closest?.('[aria-hidden=true]'))
      throw Error('close needs the active dialog owner');
  }
  if(!node)return;
  const popover=node.matches(':popover-open');
  if(!popover&&!node.open)return;
  const row=focusRows.get(node);
  browserCommands.push([()=>{
    if(node!==mountedDialog(id,key)||focusRows.get(node)!==row)return;
    if(popover){
      if(node.matches(':popover-open'))node.hidePopover();
    }else if(node.open)node.close();
  }]);
}

// Public IDs address unique mounts. Keep the row ID for when a second copy appears.
const scopedIds=new WeakMap();
function mountedIds(){
  const root=r.getRootNode();
  for(const [id,{nodes}] of focusTargets){
    const live=liveTargets(nodes);
    const target=live.size===1?live.values().next().value:null;
    for(const node of nodes){
      const scoped=scopedIds.get(node);
      if(scoped&&node!==target){node.id=scoped;scopedIds.delete(node);}
    }
    if(target&&focusRows.get(target)?.[0]&&target.id!==id&&!root.getElementById(id)){
      scopedIds.set(target,target.id);
      target.id=id;
    }
  }
}

function mountedReferences(records){
  if(records.length&&!records.some(record=>record.type==='attributes'||
    [...record.addedNodes,...record.removedNodes].some(node=>node.nodeType===1)))return;
  refreshFocusRecords(focusObserver.takeRecords());
  mountedIds();
  for(const node of r.querySelectorAll(refSelector)){
    for(const [i,attr] of refAttrs.entries()){
      const raw=node.getAttribute(attr);
      if(raw===null)continue;
      const ids=raw.match(/[^\t\n\f\r ]+/g)??[];
      const names=[];
      for(const id of ids){
        const target=mountedTarget(id,node.dataset.k?.replace(/^n[0-9]+/,''));
        if(!target||i>=4&&target.closest('[inert],[hidden],[aria-hidden=true]'))break;
        names.push(target.id);
      }
      const name=refNames[i];
      if(!ids.length||names.length!==ids.length||i>=3&&ids.length>1)node.removeAttribute(name);
      else if(node.getAttribute(name)!==names.join(' '))node.setAttribute(name,names.join(' '));
    }
  }
  for(const {target,attributeName} of records){
    const index=refAttrs.indexOf(attributeName);
    if(index>=0&&!target.hasAttribute(attributeName))target.removeAttribute(refNames[index]);
  }
}
new MutationObserver(mountedReferences).observe(r,{subtree:true,childList:true,attributes:true,attributeFilter:['id','inert','hidden','aria-hidden','data-route-top','data-route-pane',...refAttrs]});
mountedReferences([]);
