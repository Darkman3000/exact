(root, signal, links) => {
  // Identity tokens let an unfinished gesture outlive removal of its control
  // without retaining the detached subtree.
  const tokens = new WeakMap();
  let press;
  const options = {capture: true, signal};
  const allowLink = links?.(root, signal);
  const controlAt = node => {
    const control = node?.closest?.(links ? 'button,[data-exact-inline-link]' : 'button');
    return control && root.contains(control) ? control : null;
  };
  function hit(event, x = event.clientX, y = event.clientY) {
    const control = controlAt(event.target);
    if (!control || control.matches(':disabled') || control.closest('[inert],[aria-disabled=true]')) return;
    // Touch targeting can snap to a nearby control. Pointer capture can
    // deliver an up to a control even when another element covers it.
    const surface = root.getRootNode();
    if (controlAt(surface.elementFromPoint(x, y)) !== control) return;
    if (!tokens.has(control)) tokens.set(control, Symbol());
    return tokens.get(control);
  }
  root.addEventListener('pointerdown', event => {
    if (event.isTrusted && event.isPrimary && event.button === 0)
      press = {id: event.pointerId, target: hit(event), x: event.clientX, y: event.clientY};
  }, options);
  root.addEventListener('pointerup', event => {
    if (event.isTrusted && press?.id === event.pointerId && press.target && hit(event) === press.target)
      press.up = {x: event.clientX, y: event.clientY};
  }, options);
  root.addEventListener('pointercancel', event => {
    if (event.isTrusted && press?.id === event.pointerId) press = null;
  }, options);
  root.addEventListener('click', event => {
    if (!event.isTrusted || !event.detail) return;
    const control = controlAt(event.target);
    const accepted = press?.up && (event.pointerId == null || event.pointerId === press.id)
      && hit(event, press.up.x, press.up.y) === press.target
      && (!control.hasAttribute("data-exact-inline-link") || allowLink?.(event, control, press));
    press = null;
    if (!control) return;
    const repeated = event.detail > 1 && (control.hasAttribute('aria-pressed') || control.dataset.destructive === 'true');
    if (!accepted || repeated) {
      event.preventDefault();
      event.stopImmediatePropagation();
    }
  }, options);
}
