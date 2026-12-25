import { useState, type ReactNode } from "react";
import { useNavigate, useSearchParams } from "react-router";
import { Check, ChevronDown, ChevronRight, CircleDot, MonitorPlay, Play as PlayIcon, Users } from "lucide-react";

import { activateUser } from "../../../api/engine";
import { Button, Callout, PageHeader, Toggle } from "../../../components";
import { ActivateDialog } from "../../../components/ActivateDialog";
import { ConsoleLine, NeedConsole } from "../../../components/NeedConsole";
import { NpSigninCard } from "../../../components/NpSignin";
import { keptAccountId, keptIdLost } from "../../../lib/accountIdMemory";
import { logAction } from "../../../lib/appLog";
import { SHARE_SCREEN_ROUTE } from "../../../lib/consoleRoutes";
import { errorText, remotePlayErrorText } from "../../../lib/errorText";
import { accountIdToHex } from "../../../lib/remoteplay";
import { signInCheck } from "../../../lib/signInCheck";
import { clearSignInMark } from "../../../lib/signInMark";
import { useAutoPair } from "../../../lib/useAutoPair";
import { useConsoleRuntime } from "../../../state/consoleStatus";
import type { SavedConsole } from "../../../state/consoles";
import { useTr } from "../../../state/lang";
import { usePlaySetupMarks } from "../../../state/playSetup";
import { useSelectedConsole } from "../../../state/selectedConsole";
import { InsecurePageHint } from "../InsecurePageHint";
import { AddUserGuide } from "./AddUserGuide";
import { PairedUsers } from "./PairedUsers";
import { PinPairForm } from "./PinPairForm";
import { SetupBar } from "./SetupBar";
import { SignInCheckPanel } from "./SignInCheckPanel";
import { SETUP_ORDER, signInFacts, untestedForPlay, userFacts, type SetupKey, type SetupState } from "./playSetup";
import { usePlaySetup } from "./usePlaySetup";

/** A step's failure in the app's own words (shown as it is, not read as the engine's error). */
class SetupStepError extends Error {}

/** Play › Set up, for the PS4 picked. */
export default function PlaySetupScreen() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page space-y-4">
      <PageHeader
        icon={MonitorPlay}
        title={tr("play_setup_title", undefined, "Set up Play")}
        description={tr(
          "play_setup_description",
          undefined,
          "Play streams your PS4 into this app over Remote Play. These steps get a console there once; each one ticks by itself when it's done.",
        )}
      />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <PlaySetup key={ps4.addr} ps4={ps4} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

/**
 * From a fresh console to a picture in the app, one step at a time. Each step the app can read
 * ticks itself (the console is asked again every few seconds); where the app can do the step, its
 * button is right there; what only the console shows (Remote Play, rest mode) the user ticks. The
 * open step is always the next one to do.
 */
function PlaySetup({ ps4 }: { ps4: SavedConsole }) {
  const tr = useTr();
  const navigate = useNavigate();
  const addr = ps4.addr;
  const s = usePlaySetup(addr);
  const homeHidden = usePlaySetupMarks((m) => m.homeHidden);
  const setHomeHidden = usePlaySetupMarks((m) => m.setHomeHidden);
  const setOn = usePlaySetupMarks((m) => m.setOn);
  const setRest = usePlaySetupMarks((m) => m.setRest);
  const [params, setParams] = useSearchParams();
  // The step shown open: the next one to do (null), one the user picked, or none. A link can name
  // one (`?step=signin`, from a stream refused because Remote Play is off).
  const linkedParam = params.get("step");
  const linked = SETUP_ORDER.includes(linkedParam as SetupKey) ? (linkedParam as SetupKey) : null;
  const [opened, setOpened] = useState<SetupKey | "none" | null>(linked);
  // A step just ticked: follow on to the new next one.
  const [seenNext, setSeenNext] = useState(s.next);
  const auto = s.pairing.autoPair;
  // Pairing with the PIN the PS4 shows: the way where the engine can't pair by itself; offered
  // under the pair step, and opened when pairing fails, where it can.
  const [pinOpen, setPinPair] = useState(false);
  const pinPair = pinOpen || !auto;
  // Add another PS4 user: opened from Play ("Stream as another user…") or Paired PS4 users.
  const addUser = params.get("add") === "user";
  const closeAddUser = () =>
    setParams(
      (p) => {
        p.delete("add");
        return p;
      },
      { replace: true },
    );
  if (seenNext !== s.next) {
    setSeenNext(s.next);
    // A PIN being typed keeps its step open: the PS4 shows it for a limited time.
    // So does a step a link named (the first reads of the console move the next step).
    setOpened(pinOpen && s.states.pair !== "ok" ? "pair" : linked && s.states[linked] !== "ok" ? linked : null);
  }
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<{ step: SetupKey; text: string } | null>(null);
  const open = opened === null ? s.next : opened === "none" ? null : opened;

  // The account ID for the user the PS4 is on, given right here.
  const [giveId, setGiveId] = useState<{ slot: number; userId: number; name: string } | null>(null);
  const [given, setGiven] = useState<string | null>(null);

  const run = async (step: SetupKey, fn: () => Promise<unknown>) => {
    setBusy(step);
    setError(null);
    try {
      await fn();
      if (step === "pair") setPinPair(false);
    } catch (e) {
      const text = e instanceof SetupStepError ? e.message : step === "pair" ? remotePlayErrorText(tr, e) : errorText(tr, e);
      setError({ step, text });
      if (step === "pair") {
        setPinPair(true);
        // Pressed on the step before it: what went wrong and the PIN are on the pair step.
        setOpened("pair");
      }
    } finally {
      await s.refresh();
      setBusy(null);
    }
  };
  const autoPair = useAutoPair(addr);
  const pairNow = () =>
    run("pair", () => {
      logAction("remote play: pair");
      return autoPair.pair();
    });

  // A console the app can't reach through the helper (not jailbroken, or the helper not sent):
  // Remote Play itself needs no helper, only the PIN pairing.
  const runtime = useConsoleRuntime(addr);
  const showStock = runtime.light === "idle" && s.states.pair !== "ok";
  const read = s.read;
  // The account ID this app set for the signed-in user, when the console no longer has it.
  const keptId = read?.userId ? keptAccountId(addr, read.userId) : null;
  const idNow = accountIdToHex(s.accountIdB64).replace(/^0x/i, "").padStart(16, "0");
  const lostId = s.states.account === "todo" && keptIdLost(keptId, s.accountIdB64 ? idNow : null) ? keptId : null;
  // The offline sign-in this app ran here, checked after the restart: what the app can read, and
  // the most likely reason when the PS4 does not show it.
  const mark = s.signInMark;
  const firmware = runtime.status?.firmware;
  const check =
    mark && s.signIn.kind !== "gone" ? signInCheck({ mark, connected: s.connected, phase: s.signIn, read, np: s.np, firmware }) : null;

  const pinForm = (
    <PinPairForm
      addr={addr}
      accountIdB64={s.accountIdB64 || null}
      onPaired={() => {
        setError(null);
        setPinPair(false);
        void s.refresh();
      }}
    />
  );

  // Came here to share the screen with a friend: that is what the end of the list leads to. The last
  // step (a first picture) comes with it.
  const forShare = params.get("for") === "share";

  const steps: Record<SetupKey, { title: string; body?: string; act?: ReactNode; always?: ReactNode }> = {
    connect: {
      title: tr("play_setup_connect_title", undefined, "Connect to your PS4"),
      body: tr(
        "play_setup_connect_body",
        undefined,
        "Jailbreak the PS4, then let the app send its helper (Connection does it). Everything below is read from the console through it.",
      ),
      act: (
        <Button size="sm" variant="primary" onClick={() => void navigate("/connection")}>
          {tr("open_connection")}
        </Button>
      ),
    },
    user: {
      title: tr("rpg_user_title", undefined, "Sign in to a user on the PS4"),
      body: tr(
        "rpg_user_body",
        undefined,
        "On the console, pick the user you will play as. Nobody has to stay on screen, but the user must be signed in. If the user has a login passcode, Play asks for it when you press Start.",
      ),
      // What the helper answered, in words and raw: a step that stays open says why.
      act:
        read && !read.signedIn ? (
          <div className="space-y-1" data-testid="play-setup-user-why">
            <p>
              {tr(
                "play_setup_user_why_none",
                undefined,
                "The helper asked the PS4 who is signed in, and it answered: nobody. Choose a user on the console's own screen with its controller. This step checks again every few seconds. If a user is already signed in and this step stays open, send the helper again from Connection, then send a bug report from the Bug Report page.",
              )}
            </p>
            <p className="break-all font-mono text-xs">
              {tr("play_setup_user_seen", { facts: userFacts(read) }, `What the PS4 said: ${userFacts(read)}`)}
            </p>
          </div>
        ) : undefined,
    },
    account: {
      title: tr("rpg_account_title", undefined, "Give that user an account ID"),
      body: tr(
        "play_setup_account_body2",
        undefined,
        "Play pairs with an account ID. A user linked to PlayStation Network already has one; an offline user needs one. The app can make it up here. Write it down: saves made afterwards are tied to it.",
      ),
      act: (
        <div className="space-y-2">
          {/* The ID this app set for this user is gone (a restart can drop it): the same one back
              in one press, read back after. */}
          {lostId && read?.userId && s.slot > 0 && (
            <Callout tone="warn" title={tr("play_setup_account_lost_title", undefined, "The account ID is gone")}>
              <div className="space-y-2" data-testid="play-setup-account-lost">
                <p>
                  {tr(
                    "play_setup_account_lost_body",
                    { id: lostId.id, user: lostId.name || read.name },
                    `This app set account ID ${lostId.id} for ${lostId.name || read.name}, and the PS4 no longer has it (a restart can drop it). Put the same ID back: saves made under it are tied to it. Then pair again if Play asks.`,
                  )}
                </p>
                <Button
                  size="sm"
                  variant="primary"
                  loading={busy === "account"}
                  disabled={busy !== null}
                  onClick={() =>
                    void run("account", async () => {
                      logAction(`users: account ID put back, slot ${s.slot}`);
                      const r = await activateUser(addr, s.slot, lostId.id, true, undefined, read.userId ?? undefined);
                      if (keptIdLost(lostId, r.accountId)) {
                        throw new SetupStepError(
                          tr(
                            "play_setup_account_not_kept",
                            { id: lostId.id },
                            `The PS4 did not keep ${lostId.id}. Send the helper again from Connection and try once more.`,
                          ),
                        );
                      }
                    })
                  }
                  data-testid="play-setup-account-reapply"
                >
                  {tr("play_setup_account_reapply", { id: lostId.id }, `Put ${lostId.id} back`)}
                </Button>
              </div>
            </Callout>
          )}
          <div className="flex flex-wrap gap-2">
            {read?.userId && s.slot > 0 && !lostId && (
              <Button
                size="sm"
                variant="primary"
                onClick={() => setGiveId({ slot: s.slot, userId: read.userId ?? 0, name: read.name || tr("users_slot", { slot: s.slot }) })}
                data-testid="play-setup-account-give"
              >
                {tr("play_setup_account_give", undefined, "Give an account ID")}
              </Button>
            )}
            <Button size="sm" variant={read?.userId && s.slot > 0 ? "ghost" : "primary"} onClick={() => void navigate("/accounts")}>
              {tr("nav_users")}
            </Button>
          </div>
        </div>
      ),
    },
    signin: {
      title: tr("rpg_signin_title", undefined, "Sign the account in to PlayStation Network (offline)"),
      body: tr(
        "play_setup_signin_body",
        undefined,
        "The PS4 only lets a signed-in account stream. Run the offline sign-in here (nothing is sent to Sony), then restart the PS4 and send the helper again: this step ticks by itself once the console is back.",
      ),
      act: s.connected ? (
        <div className="space-y-2">
          <p className="text-xs" data-testid="play-setup-signin-restart">
            {tr(
              "play_setup_signin_after_restart",
              undefined,
              "After the restart, check step 3 again: if the account ID is gone, it offers to put the same one back. Run the sign-in again only if this step is still open after that.",
            )}
          </p>
          <NpSigninCard addr={addr} users={null} name={read?.name} onChanged={() => void s.refresh()} />
          <p className="break-all font-mono text-xs" data-testid="play-setup-signin-facts">
            {tr("play_setup_user_seen", { facts: signInFacts(s.np) }, `What the PS4 said: ${signInFacts(s.np)}`)}
          </p>
        </div>
      ) : undefined,
    },
    service: {
      title: tr("rpg_service_title", undefined, "Turn Remote Play on"),
      body: tr("rps_rp_enabled_how"),
      // Only the PS4 shows its switch: the app can't read it.
      act: (
        <div className="flex flex-wrap gap-2">
          {/* The helper can turn it on and pair in one go (it asks before it changes the setting). */}
          {auto && (
            <Button
              size="sm"
              variant="primary"
              loading={busy === "pair"}
              disabled={busy !== null || !s.connected}
              onClick={() => void pairNow()}
              data-testid="play-setup-service-pair"
            >
              {tr("rp_turn_on_ask_yes", undefined, "Turn on and pair")}
            </Button>
          )}
          <Button size="sm" variant={auto ? "ghost" : "primary"} onClick={() => setOn(addr, true)} data-testid="play-setup-service-done">
            {tr("rps_tick")}
          </Button>
        </div>
      ),
      // It stays greyed out for an account that is not signed in.
      always: (
        <div className="space-y-2">
          {s.states.service === "ok" && !s.pairing.paired && (
            <Button size="sm" variant="ghost" onClick={() => setOn(addr, false)}>
              {tr("play_setup_rest_undo", undefined, "Not done yet")}
            </Button>
          )}
          <p className="text-xs" data-testid="play-setup-service-grey">
            {tr(
              "play_setup_service_greyed",
              undefined,
              "If it is greyed out or will not switch on, the account is not signed in yet: do step 4 first.",
            )}
          </p>
        </div>
      ),
    },
    rest: {
      title: tr("rpg_rest_title", undefined, "Let the PS4 be woken from rest mode"),
      body:
        tr(
          "rpg_rest_body",
          undefined,
          "Settings › Power Save Settings › Set Features Available in Rest Mode: turn on Stay Connected to the Internet and Enable Turning On PS4 from Network. Without them, a console in rest mode cannot be woken and its network sleeps after a few seconds. Only the console can show these.",
        ) +
        " " +
        tr(
          "play_setup_rest_optional",
          undefined,
          "Optional: only needed to start Play while the PS4 is in rest mode. If you turn the console on yourself, skip this step.",
        ),
      act:
        s.states.rest === "ok" ? (
          <Button size="sm" variant="ghost" onClick={() => setRest(addr, false)}>
            {tr("play_setup_rest_undo", undefined, "Not done yet")}
          </Button>
        ) : (
          <Button size="sm" variant="primary" onClick={() => setRest(addr, true)} data-testid="play-setup-rest-done">
            {tr("play_setup_rest_done", undefined, "I've turned these on")}
          </Button>
        ),
    },
    pair: {
      title: tr("rpg_pair_title", undefined, "Pair this app with the console"),
      body: auto
        ? tr(
            "play_setup_pair_body",
            undefined,
            "One press registers this app with the PS4 (like pairing the PS Remote Play app) and keeps its keys on this device. Streaming, waking and signing in all use them; pair again after resetting the console or changing the user.",
          )
        : undefined,
      act: auto ? (
        <Button
          size="sm"
          variant="primary"
          loading={busy === "pair"}
          disabled={busy !== null || !s.connected}
          onClick={() => void pairNow()}
          data-testid="play-setup-pair"
        >
          {tr("play_setup_pair", undefined, "Pair")}
        </Button>
      ) : undefined,
      // Needs no helper, so it is there whatever the steps above say.
      always: (
        <div className="space-y-2">
          {s.stalePairing && (
            <p className="text-xs text-[var(--color-warn)]" data-testid="play-setup-pair-stale">
              {tr(
                "play_setup_pair_stale",
                undefined,
                "This PS4 doesn't recognise the saved pairing any more. Press Pair to pair again.",
              )}
            </p>
          )}
          <PairedUsers addr={addr} read={read} />
          {error?.step === "pair" && auto && (
            <p className="text-xs" data-testid="play-setup-pair-fallback">
              {tr(
                "play_setup_pair_failed_try_pin",
                undefined,
                "Automatic pairing did not work on this console. Pair with the PIN shown on the PS4 instead:",
              )}
            </p>
          )}
          {auto && (
            <button
              type="button"
              className="text-xs font-medium text-[var(--color-accent)] hover:underline"
              aria-expanded={pinOpen}
              onClick={() => setPinPair((v) => !v)}
              data-testid="play-setup-pin-pair"
            >
              {tr("play_setup_pair_with_pin", undefined, "Pair with the PIN shown on the PS4")}
            </button>
          )}
          {pinPair && pinForm}
        </div>
      ),
    },
    play: {
      title: tr("play_setup_play_title", undefined, "Play"),
      body: tr(
        "play_setup_play_body",
        undefined,
        "Open Play and press Start: the app wakes the console if it is resting, signs in, and streams. This step ticks with the first picture.",
      ),
      act: forShare ? undefined : (
        <Button size="sm" variant="primary" leftIcon={<PlayIcon size={14} />} onClick={() => void navigate("/play")}>
          {tr("play_setup_start", undefined, "Start playing")}
        </Button>
      ),
    },
  };

  const { done, total } = s.progress;
  const goOn = forShare ? (
    <Button size="sm" variant="primary" leftIcon={<Users size={14} aria-hidden />} onClick={() => void navigate(SHARE_SCREEN_ROUTE)} data-testid="play-setup-to-share">
      {tr("friend_share_title", undefined, "Share your screen with a friend")}
    </Button>
  ) : null;
  return (
    <>
      {autoPair.dialog}
      {giveId && (
        <ActivateDialog
          addr={addr}
          user={{ ...giveId, accountId: null }}
          onClose={() => setGiveId(null)}
          onDone={(text) => {
            setGiveId(null);
            setGiven(text);
            void s.refresh();
          }}
        />
      )}
      {/* Before anyone pairs a console: on plain http the browser hides controllers from the page
          and keeps its best video path for secure pages (the stream still plays, the simpler way). */}
      <InsecurePageHint />
      <div className="surface-panel space-y-4 p-5" data-testid="play-setup">
        <div className="space-y-1.5">
          <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
            <span className="font-medium">
              {s.next === null || (forShare && s.ready)
                ? tr("play_setup_all_done", undefined, "Play is ready")
                : tr("play_setup_progress", { done, total }, `${done} of ${total} done`)}
            </span>
            {forShare && s.ready && goOn}
            {s.next === null && !forShare && (
              <Button size="sm" variant="primary" leftIcon={<PlayIcon size={14} />} onClick={() => void navigate("/play")}>
                {tr("nav_play_short")}
              </Button>
            )}
          </div>
          <SetupBar done={done} total={total} color="var(--color-good)" />
        </div>
        {untestedForPlay(firmware) && (
          <Callout tone="info" title={tr("play_setup_untested_fw_title", { firmware: firmware ?? "" })}>
            <p data-testid="play-setup-untested-firmware">{tr("play_setup_untested_fw_body", { firmware: firmware ?? "" })}</p>
          </Callout>
        )}
        {showStock && (
          <Callout
            tone="info"
            title={tr("play_setup_stock_title", undefined, "PS4 not jailbroken? Remote Play still works")}
          >
            <div className="space-y-2" data-testid="play-setup-stock">
              <p>
                {tr("rps_rp_enabled_how")}{" "}
                {tr(
                  "play_setup_stock_body",
                  undefined,
                  "The steps below that need the helper can stay open. Play Room, starting a game from here and the console's own checks need a jailbroken PS4 with the helper.",
                )}
              </p>
              <Button
                size="sm"
                variant="primary"
                onClick={() => {
                  setOpened("pair");
                  setPinPair(true);
                }}
                data-testid="play-setup-stock-pin"
              >
                {tr("play_setup_pair_with_pin", undefined, "Pair with the PIN shown on the PS4")}
              </Button>
            </div>
          </Callout>
        )}
        {/* The user the offline sign-in was run for is not on the PS4 any more: the steps below
            now read another user, which looks like the app forgetting everything. */}
        {s.signIn.kind === "gone" && (
          <Callout
            tone="warn"
            title={tr(
              "play_setup_user_gone_title",
              { user: s.signIn.mark.name },
              `${s.signIn.mark.name} is no longer on the PS4`,
            )}
          >
            <div className="space-y-2" data-testid="play-setup-user-gone">
              <p>
                {tr(
                  "play_setup_user_gone_body",
                  { user: s.signIn.mark.name },
                  `This app ran the offline sign-in for ${s.signIn.mark.name}, and since the PS4 restarted, that user is gone from it. The steps below now read the user that is signed in on the PS4. Creating ${s.signIn.mark.name} again and repeating the steps is likely to end the same way.`,
                )}
              </p>
              <p>
                {s.signIn.mark.slot > 1
                  ? tr(
                      "play_setup_user_gone_other_slot",
                      { user: s.signIn.mark.name, slot: s.signIn.mark.slot },
                      `${s.signIn.mark.name} was account ${s.signIn.mark.slot}, not the PS4's first account, and the sign-in tool also writes onto account 1. Play as the PS4's first user instead: sign in to it on the PS4, then do steps 3 and 4 for it and restart.`,
                    )
                  : tr(
                      "play_setup_user_gone_first_slot",
                      undefined,
                      "Please save a report on the Bug Report page before trying again: it carries what the PS4 held for each user, which is what we need to see why.",
                    )}
              </p>
              <Button
                size="sm"
                variant="secondary"
                onClick={() => {
                  clearSignInMark(addr);
                  void s.refresh();
                }}
                data-testid="play-setup-user-gone-ok"
              >
                {tr("play_setup_user_gone_ok", undefined, "OK, set up the user that is there")}
              </Button>
            </div>
          </Callout>
        )}
        {mark && check && (
          <SignInCheckPanel addr={addr} check={check} mark={mark} now={read?.name ?? ""} firmware={firmware} onOpen={(k) => setOpened(k)} />
        )}
        {addUser && (
          <AddUserGuide
            users={s.pairing.users}
            read={read}
            connected={s.connected}
            autoPair={auto}
            userReady={(["user", "account", "signin"] as const).every((k) => s.states[k] === "ok")}
            pairing={busy === "pair"}
            pairError={error?.step === "pair" ? error.text : null}
            onPair={() => void pairNow()}
            onPin={() => {
              setOpened("pair");
              setPinPair(true);
            }}
            onClose={closeAddUser}
          />
        )}
        {given && (
          <Callout tone="success" title={given} onDismiss={() => setGiven(null)} />
        )}
        <ol className="space-y-2">
          {SETUP_ORDER.map((key, i) => {
            const st = s.states[key];
            const isOpen = open === key;
            const step = steps[key];
            const unread = st === "wait" && !!s.readError && !read;
            return (
              <li
                key={key}
                className={`rounded-xl border p-3 transition-colors ${
                  isOpen ? "border-[var(--color-accent)]" : "border-[var(--color-border)]"
                }`}
                data-step={key}
                data-state={st}
              >
                <button
                  type="button"
                  className="flex w-full items-center gap-3 text-start"
                  aria-expanded={isOpen}
                  onClick={() => setOpened(isOpen ? "none" : key)}
                >
                  <StepMark state={st} n={i + 1} />
                  <span className={`min-w-0 flex-1 text-sm ${st === "todo" || st === "manual" ? "font-medium" : ""}`}>
                    {step.title}
                  </span>
                  <StateText state={st} tr={tr} />
                  {isOpen ? <ChevronDown size={16} aria-hidden /> : <ChevronRight size={16} className="rtl:rotate-180" aria-hidden />}
                </button>
                {isOpen && (
                  <div className="mt-2 space-y-3 ps-9 text-sm text-[var(--color-muted)]">
                    {step.body && <p>{step.body}</p>}
                    {st !== "wait" && !(key === "service" && st === "ok") && step.act}
                    {/* A read that failed is not "do the steps above": they may all be done. */}
                    {unread && (
                      <Callout
                        tone="warn"
                        title={tr("play_setup_read_failed", undefined, "Couldn't read the PS4's settings. Trying again…")}
                      >
                        <span className="break-all text-xs">{errorText(tr, s.readError)}</span>
                      </Callout>
                    )}
                    {st === "wait" && !unread && (
                      <p className="text-xs">
                        {tr("play_setup_wait", undefined, "Do the steps above first; this one opens when they're done.")}
                      </p>
                    )}
                    {error?.step === key && <Callout tone="error" title={error.text} />}
                    {step.always}
                  </div>
                )}
              </li>
            );
          })}
        </ol>
        <p className="text-xs text-[var(--color-muted)]">{tr("np_untested")}</p>
        <Toggle
          checked={!homeHidden}
          onChange={(on) => setHomeHidden(!on)}
          label={tr("play_home_show", undefined, "Show Play on Home")}
        />
      </div>
    </>
  );
}

function StepMark({ state, n }: { state: SetupState; n: number }) {
  const tone =
    state === "ok"
      ? "bg-[color-mix(in_srgb,var(--color-good)_18%,transparent)] text-[var(--color-good)]"
      : state === "todo" || state === "manual"
        ? "bg-[color-mix(in_srgb,var(--color-accent)_18%,transparent)] text-[var(--color-accent)]"
        : "bg-[var(--color-surface-3)] text-[var(--color-muted)]";
  return (
    <span className={`grid h-6 w-6 shrink-0 place-items-center rounded-full text-xs font-semibold ${tone}`} aria-hidden>
      {state === "ok" ? <Check size={13} /> : n}
    </span>
  );
}

function StateText({ state, tr }: { state: SetupState; tr: ReturnType<typeof useTr> }) {
  const text =
    state === "ok"
      ? tr("play_setup_state_done", undefined, "Done")
      : state === "todo"
        ? tr("play_setup_state_todo", undefined, "To do")
        : state === "manual"
          ? tr("rpg_on_console", undefined, "check on the console")
          : state === "optional"
            ? tr("play_setup_state_optional", undefined, "Optional")
            : tr("play_setup_state_wait", undefined, "Waiting");
  return (
    <span className="flex shrink-0 items-center gap-1 text-xs text-[var(--color-muted)]">
      {state === "manual" && <CircleDot size={10} aria-hidden />}
      {text}
    </span>
  );
}
