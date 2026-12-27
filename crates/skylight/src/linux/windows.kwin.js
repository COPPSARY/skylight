// Runs inside KWin for as long as the island does. Wayland lets no program see
// the windows of others, so this tells the island where they are. The island
// fills in TO, its own name on the message bus. Works on Plasma 5 and 6.

const list = () => workspace.windowList ? workspace.windowList() : workspace.clientList();
const active = () => workspace.activeWindow !== undefined ? workspace.activeWindow : workspace.activeClient;

// On the desktop and activity that are showing now.
function here(w) {
    if (w.activities && w.activities.length && w.activities.indexOf(workspace.currentActivity) < 0)
        return false;
    if (w.onAllDesktops)
        return true;
    if (w.desktops !== undefined)
        return !w.desktops.length || w.desktops.indexOf(workspace.currentDesktop) >= 0;
    return w.desktop === workspace.currentDesktop;
}

const app = w => (w.normalWindow || w.dialog || w.utility) && !w.skipTaskbar;

let told = '';
function tell() {
    const front = active();
    // Plasma 5 has them in the order they were opened, and each knows its place.
    // Before 5.25 none does, but the active one is in front.
    const stacked = workspace.stackingOrder || list().slice().sort((a, b) =>
        (a.stackingOrder - b.stackingOrder) || ((a === front) - (b === front)));
    const all = stacked.filter(app);
    const seen = all.filter(w => !w.minimized && here(w));
    const screen = workspace.virtualScreenGeometry;
    const now = JSON.stringify({
        screen: [screen.x, screen.y, screen.width, screen.height],
        windows: seen.map(w => {
            const r = w.frameGeometry;
            return [Math.max(w.pid, 0), r.x, r.y, r.width, r.height, !!w.fullScreen, w === front];
        }),
        pids: all.map(w => Math.max(w.pid, 0)),
    });
    if (now !== told) {
        told = now;
        callDBus(TO, PATH, FACE, 'Windows', now);
    }
}

// Moving a window changes it many times a second.
const wait = new QTimer();
wait.singleShot = true;
wait.interval = 60;
wait.timeout.connect(tell);
const soon = () => { if (!wait.active) wait.start(); };

// Signals go by different names in Plasma 5 and 6.
function on(from, names) {
    names.forEach(n => { if (from[n] && from[n].connect) from[n].connect(soon); });
}

function follow(w) {
    on(w, ['frameGeometryChanged', 'minimizedChanged', 'fullScreenChanged', 'desktopChanged',
        'desktopsChanged', 'activitiesChanged', 'skipTaskbarChanged', 'stackingOrderChanged']);
}

on(workspace, ['windowRemoved', 'clientRemoved', 'windowActivated', 'clientActivated',
    'clientMinimized', 'clientUnminimized', 'currentDesktopChanged', 'currentActivityChanged',
    'virtualScreenGeometryChanged', 'virtualScreenSizeChanged']);
const added = w => { if (w) { follow(w); soon(); } };
if (workspace.windowAdded)
    workspace.windowAdded.connect(added);
else
    workspace.clientAdded.connect(added);
list().forEach(follow);
tell();
