(() => {
const { ic } = AW;
let sheet = false;
let added = false;
const meter = (value, label) => `<span class="machine-meter"><i style="--used:${value}%"></i>${label}</span>`;
const row = (icon, name, cpu, memory, access) => `<div class="machine-row">
  <span class="machine-name">${ic(icon, 22)}<span><b>${name}</b><small>● Ready</small></span></span>
  ${meter(cpu, cpu + '%')}${meter(memory, memory + '%')}<span>${access}</span>${ic('more', 16)}
</div>`;

ZoesDesktop.register('machines', {
  enter() { sheet = false; added = false; },
  render() {
    return `<div class="pane machine-page">
      <div class="bar"><span class="crumbs">Settings <i>/</i> Machines</span></div>
      <div class="machine-content">
        <header><div><h2>Machines</h2><small>${added ? 4 : 3} ready</small></div><button class="pbtn primary" data-act="add-machine">${ic('plus', 15)}Add machine</button></header>
        <div class="machine-table"><div class="machine-row machine-label"><span>Machine</span><span>CPU</span><span>Memory</span><span>Access</span></div>
        ${row('laptop', 'This Mac', 11, 39, 'Local')}
        <div class="machine-group">Other machines</div>
        ${row('server', 'devbox', 38, 61, 'SSH')}
        ${row('laptop', 'Mac mini', 12, 24, 'On your network')}
        ${added ? row('server', 'build-linux', 8, 21, 'SSH') : ''}
        </div>
      </div>
      ${sheet ? `<div class="machine-veil"><div class="machine-sheet"><h3>Add a machine</h3>
        <div class="machine-fields">${[['Address','build-linux'],['Port','22'],['Username','dev'],['Password','Optional']].map(([key,value]) => `<label>${key}<span>${value}</span></label>`).join('')}</div>
        <p>Nothing is changed in your ~/.ssh</p>
        <footer><button class="pbtn" data-act="cancel-machine">Cancel</button><button class="pbtn primary" data-act="connect-machine">Connect</button></footer>
      </div></div>` : ''}</div>`;
  },
  act(action) {
    if (action === 'connect-machine') added = true;
    sheet = action === 'add-machine';
    ZoesDesktop.api.draw();
  },
});
ZoesTour.define('machines', [
  ['wait', 2200], ['click', '[data-act="add-machine"]'],
  ['wait', 1900], ['click', '[data-act="connect-machine"]'], ['wait', 2500],
]);
})();
