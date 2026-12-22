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
  const menu=popoverCommand(['showPopover',trigger.dataset.exactContext,trigger],trigger.dataset.k?.replace(/^n[0-9]+/,''));
  if(!menu)return;
  e.preventDefault();
  if(e.isTrusted&&e.buttons&&e.pointerType==='mouse'&&
     menu.popover!=='manual'&&menu.matches(':popover-open')){
    // Light dismissal precedes pointerup. Catch outside releases behind the
    // items so the browser can still deliver a drag to the item it hits.
    menu.dataset.exactContextPress='';
    const listeners=new AbortController(),{signal}=listeners;
    function finish(){
      delete menu.dataset.exactContextPress;
      listeners.abort();
    }
    function release(event){
      if(event.pointerType==='mouse')finish();
    }
    for(const type of ['pointerup','pointercancel','pointerdown'])
      window.addEventListener(type,release,{capture:true,signal});
    for(const type of ['blur','pagehide'])
      window.addEventListener(type,finish,{signal});
    menu.addEventListener('beforetoggle',finish,{signal});
    r.addEventListener('exact-retire',finish,{signal});
  }
  if(!menu.contains(menu.getRootNode().activeElement))
    menu.querySelector('button:enabled:not([aria-disabled=true]),a[href],[tabindex="0"]')?.focus();
}
r.addEventListener('contextmenu',contextPopover);
/*}else{*//*}context*/
