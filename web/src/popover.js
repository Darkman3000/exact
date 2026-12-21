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
     menu.popover!=='manual'&&menu.matches(':popover-open'))
    menu.setPointerCapture(e.pointerId);
  if(!menu.contains(menu.getRootNode().activeElement))
    menu.querySelector('button:enabled:not([aria-disabled=true]),a[href],[tabindex="0"]')?.focus();
}
r.addEventListener('contextmenu',contextPopover);
/*}else{*//*}context*/
