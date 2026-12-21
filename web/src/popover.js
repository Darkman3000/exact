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
  const {exactContext:id,k}=trigger.dataset,key=k?.replace(/^n[0-9]+/,'');
  function open(){
    const menu=popoverCommand(['showPopover',id,trigger],key);
    if(!menu)return;
    if(!menu.contains(menu.getRootNode().activeElement))
      menu.querySelector('button:enabled:not([aria-disabled=true]),a[href],[tabindex="0"]')?.focus();
    return menu;
  }
  // Some browsers dispatch contextmenu on press, then light-dismiss on release.
  if(e.pointerType==='mouse'&&(e.buttons&2)){
    const menu=focusById(id,key,node=>node);
    if(menu?.popover==null)return;
    const controller=new AbortController(),options={signal:controller.signal};
    const cancel=()=>controller.abort();
    r.addEventListener('exact-retire',cancel,options);
    window.addEventListener('blur',cancel,options);
    for(const type of ['pointerdown','pointercancel','keydown'])
      window.addEventListener(type,cancel,{...options,capture:true});
    window.addEventListener('pointerup',up=>{
      if(up.pointerId!==e.pointerId)return;
      cancel();
      if(r.contains(trigger)&&trigger.dataset.k===k&&trigger.dataset.exactContext===id&&
        focusById(id,key,node=>node)===menu)open();
    },{...options,capture:true});
  }else if(!open())return;
  e.preventDefault();
}
r.addEventListener('contextmenu',contextPopover);
/*}else{*//*}context*/
