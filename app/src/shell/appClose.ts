// R101: pressing the window X or quitting the app is a project close. The Tauri layer holds the
// close and sends `app:close-requested`; this runs the same close guards as switching projects
// (EDT's last mask submit, the export question, PRJ's `unsaved`) and exits only once the project
// closed. A refused or cancelled close keeps the app open. R110: the app exits 10 s after the
// ack anyway unless a close question is on screen, so this reports the question showing and going,
// and a dismissed quit.
// FR-UPD-08: the run takes its final action as a parameter: `app_exit` for a quit, the update's
// install for Install & restart (through shared/appClose.ts). FR-UPD-09: a quit during an update's
// guard run joins it and ends in `app_exit`; a quit during the download exits at once.
import {
  appCloseAck,
  appCloseAsking,
  appCloseGuard,
  appCloseUnguard,
  appExit,
  onEvent,
} from '../api';
import { provideGuardedClose, type FinalAction } from '../shared/appClose';
import { projectStore } from '../store/project';

/** The guard run under way: a later close request shares it (R109), so it settles with the
 *  first. */
let pending: Promise<void> | null = null;
/** What the run does once the guards pass. A quit joining an update's run makes it an exit. */
let final: FinalAction = appExit;
/** The close was refused with `unsaved`: "Close anyway" still ends in the final action, Dismiss
 *  doesn't. */
let awaitingForce = false;
/** The guards passed and a final action other than the exit runs (an update downloading). */
let finishing = false;
/** The close question state last told to the app (R110). */
let reported = false;

const isQuit = (action: FinalAction) => action === appExit;

/** One close request: closes the open project through its guards, then exits. A request while
 *  one runs gets the same promise. */
export function quit(): Promise<void> {
  return guardedClose(appExit);
}

/** FR-UPD-08: closes the open project through its guards, then runs `action`. A request while a
 *  run is under way joins it (a quit makes it end in `app_exit`, and nothing is asked again). */
export function guardedClose(action: FinalAction): Promise<void> {
  if (finishing) {
    // FR-UPD-09: the update downloads and no project is open: a quit abandons it and exits.
    return isQuit(action) ? appExit() : Promise.resolve();
  }
  if (pending || awaitingForce) {
    if (isQuit(action)) final = appExit;
    return pending ?? Promise.resolve();
  }
  final = action;
  pending = run().finally(() => {
    pending = null;
  });
  return pending;
}

/** FR-UPD-09: the guards passed and the update runs: an agent's project request is refused. */
export function closingDown(): boolean {
  return finishing;
}

async function run(): Promise<void> {
  awaitingForce = false;
  if (projectStore.get().project) await projectStore.close();
  const s = projectStore.get();
  if (s.project) {
    awaitingForce = s.error?.code === 'unsaved';
    // Refused or kept (Keep exporting): the quit is off (R110), and so is an update.
    if (!awaitingForce) drop();
    return;
  }
  await finish();
}

/** The run ended without its final action. */
function drop(): void {
  final = appExit;
  void appCloseAsking(false, true);
}

/** The guards passed: the final action, once. */
async function finish(): Promise<void> {
  const action = final;
  final = appExit;
  if (isQuit(action)) return appExit();
  finishing = true;
  try {
    await action();
  } finally {
    finishing = false;
  }
}

/** R110: tells the app when a close question shows or goes. */
function report(): void {
  const now = projectStore.closeAsking();
  if (now === reported) return;
  reported = now;
  void appCloseAsking(now);
}

/** Follows the project after an `unsaved` refusal: closed → the final action (exit, or the
 *  update); the question gone → stay. */
function follow(): void {
  if (!awaitingForce || pending) return;
  const s = projectStore.get();
  if (!s.project) {
    awaitingForce = false;
    void finish();
  } else if (s.error?.code !== 'unsaved') {
    // Dismissed: the quit is off (R110), and so is an update.
    awaitingForce = false;
    drop();
  }
}

/** Listens for close requests and tells the app the guards are in place. Returns the removal,
 *  which tells the app they're gone (R109: a crash unmounts the root, and X must still close). */
export function installAppClose(): () => void {
  reported = false;
  const unprovide = provideGuardedClose(guardedClose);
  const unsubscribe = projectStore.subscribe(() => {
    report();
    follow();
  });
  const listening = onEvent('app:close-requested', () => {
    // R109: acked at once (the app closes anyway if no ack comes within 3 s, R110: or if the
    // close doesn't end within 10 s while no question shows), and run only if the app sent it:
    // another window's copy is ignored.
    void appCloseAck().then((asked) => (asked ? quit() : undefined));
  });
  const guarded = listening.then(
    () => appCloseGuard().then(() => true),
    () => false, // No core (a plain browser): nothing to guard.
  );
  return () => {
    unsubscribe();
    unprovide();
    awaitingForce = false;
    final = appExit;
    void listening.then(
      (off) => off(),
      () => undefined,
    );
    void guarded.then((was) => (was ? appCloseUnguard() : undefined));
  };
}
