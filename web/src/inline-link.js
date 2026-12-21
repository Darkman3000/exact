(root, signal) => {
  root.addEventListener('keydown', e => {
    const link = e.target;
    if (e.key !== 'Enter' || e.defaultPrevented || e.isComposing ||
        e.metaKey || e.ctrlKey || e.altKey || e.shiftKey ||
        link.dataset?.exactInlineLink !== 'enter' || !root.contains(link) ||
        link.closest('[inert],[aria-disabled=true],[disabled]')) return;
    e.preventDefault();
    if (!e.repeat) link.click();
  }, {signal});
  return (event, link, {x, y, up}) => {
    if (event.detail > 1) return false;
    if (x === up.x && y === up.y) return true;
    const selection = link.ownerDocument.getSelection();
    return !selection || selection.isCollapsed || !selection.containsNode(link, true);
  };
}
