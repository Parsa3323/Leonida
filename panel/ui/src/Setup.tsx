import { useState } from "react";
import { ArrowLeft } from "lucide-react";
import { api } from "./api";

interface Step {
  title: string;
  about: string;
}

const STEPS: Step[] = [
  { title: "Welcome to Leonida Panel", about: "A few questions and your panel is ready. First, the setup code printed in the panel's log, so only you can set it up" },
  { title: "Name your panel", about: "People see it in Leonida, above the servers you give them" },
  { title: "Where is it?", about: "The address people reach this panel at. It goes into the sign-in links you share" },
  { title: "Your username", about: "You sign in to the panel with it. Only you, the owner, use this account" },
  { title: "Your password", about: "At least 8 characters. A long phrase you don't use anywhere else is best" },
];

/** The first run, one question at a time. */
export default function Setup({ mark, onDone }: { mark: React.ReactNode; onDone: () => void }) {
  const [step, setStep] = useState(0);
  const [code, setCode] = useState("");
  const [name, setName] = useState("");
  const [address, setAddress] = useState(window.location.origin);
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [again, setAgain] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const addr = address.trim();
  const plain = addr.startsWith("http://") && !/^http:\/\/(localhost|127\.|\[::1\])/.test(addr);
  const ready = [
    code.trim().length > 0,
    name.trim().length > 0,
    addr === "" || /^https?:\/\/[^/\s]+/.test(addr),
    username.trim().length > 0,
    password.length >= 8 && password === again,
  ][step];

  const next = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!ready || busy) return;
    setError(null);
    setBusy(true);
    try {
      if (step === 0) await api.checkCode(code.trim());
      if (step === STEPS.length - 1) {
        await api.setup({ code: code.trim(), name: name.trim(), address: addr, username: username.trim(), password });
        onDone();
        return;
      }
      setStep((s) => s + 1);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const { title, about } = STEPS[step];
  const last = step === STEPS.length - 1;

  return (
    <main className="center">
      <form className="dialog onboard" onSubmit={next}>
        <span className="card-mark">{mark} Leonida Panel</span>
        <div className="steps" aria-label={`Step ${step + 1} of ${STEPS.length}`}>
          {STEPS.map((_, i) => (
            <span key={i} className={i <= step ? "done" : ""} />
          ))}
        </div>
        {/* Keyed, so each question rises in. */}
        <div className="step" key={step}>
          <h1>{title}</h1>
          <p className="dialog-text">{about}</p>
          {step === 0 && (
            <label>
              Setup code
              <input className="field mono" value={code} onChange={(e) => setCode(e.target.value)} autoFocus spellCheck={false} autoComplete="off" placeholder="8 letters and digits" />
            </label>
          )}
          {step === 1 && (
            <label>
              Panel name
              <input className="field" value={name} onChange={(e) => setName(e.target.value)} autoFocus placeholder="Like My VPN" maxLength={64} />
            </label>
          )}
          {step === 2 && (
            <label>
              Address
              <input className="field" value={address} onChange={(e) => setAddress(e.target.value)} autoFocus spellCheck={false} placeholder="https://vpn.example.com" />
              {plain ? (
                <small className="note-warn">Without https://, passwords cross the network unencrypted. The docs show how to add it</small>
              ) : (
                <small>You can change it later in Settings</small>
              )}
            </label>
          )}
          {step === 3 && (
            <label>
              Username
              <input className="field" value={username} onChange={(e) => setUsername(e.target.value)} autoFocus autoComplete="username" spellCheck={false} />
            </label>
          )}
          {step === 4 && (
            <>
              <label>
                Password
                <input className="field" type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoFocus autoComplete="new-password" />
              </label>
              <label>
                Password again
                <input className="field" type="password" value={again} onChange={(e) => setAgain(e.target.value)} autoComplete="new-password" />
                {again && password !== again && <small className="error">The two passwords are different</small>}
              </label>
            </>
          )}
        </div>
        {error && <p className="error">{error}</p>}
        <div className="import-actions">
          {step > 0 && (
            <button type="button" className="ghost push" onClick={() => (setError(null), setStep((s) => s - 1))}>
              <ArrowLeft size={16} strokeWidth={1.5} /> Back
            </button>
          )}
          <span className="step-count">
            {step + 1} of {STEPS.length}
          </span>
          <button className="primary" disabled={!ready || busy}>
            {busy && last ? "Setting up" : busy && step === 0 ? "Checking" : last ? "Finish" : "Continue"}
          </button>
        </div>
      </form>
    </main>
  );
}
