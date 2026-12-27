// Brings up the window used last, of the first process in PIDS that has one.
// The island fills in PIDS. It runs once. Works on Plasma 5 and 6.

// Plasma 5 has them in the order they were opened, and each knows its place.
const all = (workspace.stackingOrder || workspace.clientList().slice().sort((a, b) => a.stackingOrder - b.stackingOrder))
    .filter(w => (w.normalWindow || w.dialog || w.utility) && !w.skipTaskbar);
const mine = PIDS.map(pid => all.filter(w => w.pid === pid).pop()).find(w => w);
if (mine) {
    mine.minimized = false;
    if (workspace.activeWindow !== undefined)
        workspace.activeWindow = mine;
    else
        workspace.activeClient = mine;
}
