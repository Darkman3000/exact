function popoverCommand([method,id,source],key){
  const anchor=typeof source==='string'?focusById(source,key,node=>node):source;
  return focusById(id,key,node=>{
    if(node.popover==null)return;
    const open=node.matches(':popover-open');
    if(method==='hidePopover'||open&&method==='togglePopover'){
      if(open)node.hidePopover();
    }else if(!open)node.showPopover(anchor?{source:anchor}:undefined);
    else if(node.ownerDocument.activeElement===node.ownerDocument.body){
      node.querySelector('[autofocus]:not(:disabled)')?.focus({preventScroll:true});
    }
    return node;
  });
}
/*context{*/function contextPopover(e){
  const trigger=e.target.closest('[data-exact-context]');
  if(!trigger?.dataset.exactContext||!r.contains(trigger))return;
  const {exactContext:id,k:row}=trigger.dataset;
  const key=row?.replace(/^n[0-9]+/,'');
  function show(){
    const menu=popoverCommand(['showPopover',id,trigger],key);
    if(menu&&!menu.contains(menu.getRootNode().activeElement))
      menu.querySelector('button:enabled:not([aria-disabled=true]),a[href],[tabindex="0"]')?.focus();
    return menu;
  }
  if(!e.buttons||e.pointerType==='touch'){
    if(show())e.preventDefault();
    return;
  }
  // A popover opened on press can be dismissed by the same button's release.
  const menu=focusById(id,key,node=>node);
  if(menu?.popover==null)return;
  e.preventDefault();
  if(menu.popover==='manual')return show();
  const listeners=new AbortController(),{signal}=listeners;
  const cancel=()=>listeners.abort();
  function finish(event){
    if(e.pointerId!=null&&event.pointerId!==e.pointerId)return;
    cancel();
    if(event.type==='pointerup'&&r.contains(trigger)&&r.contains(menu)&&
       trigger.dataset.k===row&&trigger.dataset.exactContext===id)show();
  }
  for(const type of ['pointerup','pointercancel','pointerdown'])
    window.addEventListener(type,finish,{signal,capture:true});
  for(const type of ['blur','pagehide'])window.addEventListener(type,cancel,{signal});
  r.addEventListener('exact-retire',cancel,{signal});
}
r.addEventListener('contextmenu',contextPopover);
/*}else{*//*}context*/
