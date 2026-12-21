const allocatedRoutes = new Map();
let allocationObserver, allocationQueued = false, allocationRecord, allocationStopped = false;
const allocationSize = new ResizeObserver(scheduleAllocation);

function routeAllocation(node, id) {
  if (allocationStopped) return;
  if (!allocatedRoutes.has(node)) allocationSize.observe(node);
  allocatedRoutes.set(node, String(id));
  scheduleAllocation();
}

function routeAllocationRemove(node) {
  if (!allocatedRoutes.delete(node)) return;
  allocationSize.unobserve(node);
  scheduleAllocation();
}

function publishAllocation(visible) {
  const entries = [];
  for (const [visit] of nav.stack) {
    const id = String(visit), node = visible.get(id);
    if (!node?.isConnected || !node.checkVisibility({visibilityProperty: true})) continue;
    const modal = node.getRootNode().querySelector('dialog:modal');
    const interactive = (!modal || modal.contains(node)) && !node.closest('[inert]')
      && getComputedStyle(node).getPropertyValue('interactivity') !== 'inert';
    entries.push({id, interactive, width: node.getBoundingClientRect().width});
  }
  const record = JSON.stringify({entries});
  if (record !== allocationRecord) {
    allocationRecord = record;
    worldApplyRecord('exact.navigation', record);
  }
}

function scheduleAllocation() {
  if (allocationQueued || allocationStopped || document.hidden) return;
  allocationQueued = true;
  queueMicrotask(() => {
    allocationQueued = false;
    if (allocationStopped || document.hidden) return;
    allocationObserver?.disconnect();
    const visible = new Map();
    const observer = allocationObserver = new IntersectionObserver(entries => {
      if (allocationObserver !== observer || document.hidden) return;
      for (const {target, intersectionRect: rect} of entries) {
        const id = allocatedRoutes.get(target);
        if (rect.width && rect.height) visible.set(id, target);
        else if (visible.get(id) === target) visible.delete(id);
      }
      publishAllocation(visible);
    });
    for (const node of allocatedRoutes.keys()) observer.observe(node);
    if (!allocatedRoutes.size) publishAllocation(visible);
  });
}

function stopAllocation() {
  allocationStopped = true;
  allocationObserver?.disconnect();
  allocationObserver = undefined;
  allocationSize.disconnect();
  allocatedRoutes.clear();
  allocationLife.abort();
}
const allocationLife = new AbortController(), allocationOptions = {signal: allocationLife.signal};
document.addEventListener('visibilitychange', scheduleAllocation, allocationOptions);
r.addEventListener('exact-retire', stopAllocation, allocationOptions);
addEventListener('pagehide', e => { if (!e.persisted) stopAllocation(); }, allocationOptions);
