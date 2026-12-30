import { useEffect, useRef, useState, type FormEvent } from "react";

interface Props {
  busy: boolean;
  error: string | null;
  onCancel: () => void;
  onSubmit: (link: string) => void;
}

const utf8 = (s: string) => btoa(String.fromCharCode(...new TextEncoder().encode(s)));

/** An SSH server to sign in to, made into a link like any other server's. */
export default function SshDialog({ busy, error, onCancel, onSubmit }: Props) {
  const [host, setHost] = useState("");
  const [port, setPort] = useState("");
  const [user, setUser] = useState("");
  const [password, setPassword] = useState("");
  const [name, setName] = useState("");
  const [key, setKey] = useState<{ name: string; text: string } | null>(null);
  const [bad, setBad] = useState<string | null>(null);
  const file = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const down = (e: KeyboardEvent) => e.key === "Escape" && !busy && onCancel();
    document.addEventListener("keydown", down);
    return () => document.removeEventListener("keydown", down);
  }, [onCancel, busy]);

  const pick = async (f?: File) => {
    if (!f) return;
    const text = await f.text();
    if (/PRIVATE KEY|PuTTY-User-Key-File/.test(text)) {
      setBad(null);
      setKey({ name: f.name, text });
    } else setBad(/^ssh-|^ecdsa-/.test(text) ? "That's the public key. Choose the private one, without .pub" : "That file isn't a private key");
  };

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const at = host.trim().replace(/^\[|\]$/g, "");
    const q = new URLSearchParams();
    if (key) {
      q.set("key", utf8(key.text));
      if (password) q.set("passphrase", password);
    }
    const pass = key ? "" : `:${encodeURIComponent(password)}`;
    const query = q.size ? `?${q}` : "";
    const label = name.trim() ? `#${encodeURIComponent(name.trim())}` : "";
    onSubmit(`ssh://${encodeURIComponent(user.trim())}${pass}@${at.includes(":") ? `[${at}]` : at}:${port.trim() || "22"}${query}${label}`);
  };

  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && !busy && onCancel()}>
      <form className="dialog" role="dialog" aria-modal="true" aria-labelledby="ssh-title" onSubmit={submit} autoComplete="off">
        <h2 id="ssh-title">Add an SSH server</h2>
        <div className="field-row">
          <label>
            Server
            <input className="field" value={host} onChange={(e) => setHost(e.target.value)} placeholder="ssh.example.com" spellCheck={false} autoCapitalize="off" autoFocus />
          </label>
          <label className="port">
            Port
            <input className="field" value={port} onChange={(e) => setPort(e.target.value.replace(/\D/g, "").slice(0, 5))} placeholder="22" inputMode="numeric" />
          </label>
        </div>
        <label>
          Username
          <input className="field" value={user} onChange={(e) => setUser(e.target.value)} spellCheck={false} autoCapitalize="off" />
        </label>
        <label>
          {key ? "Private key's password, if it has one" : "Password"}
          <input className="field" type="password" value={password} onChange={(e) => setPassword(e.target.value)} />
        </label>
        <label>
          Name
          <input className="field" value={name} onChange={(e) => setName(e.target.value)} placeholder="Optional" />
        </label>
        <button type="button" className="ghost key-file" onClick={() => (key ? setKey(null) : file.current?.click())}>
          {key ? <bdi>Remove the key {key.name}</bdi> : "Use a private key"}
        </button>
        <input
          ref={file}
          type="file"
          hidden
          onChange={(e) => {
            void pick(e.target.files?.[0]);
            e.target.value = "";
          }}
        />
        {(bad ?? error) && <p className="error">{bad ?? error}</p>}
        <div className="import-actions">
          <button type="button" className="ghost" onClick={onCancel} disabled={busy}>
            Cancel
          </button>
          <button className="primary" disabled={busy || !host.trim() || !user.trim() || (!password && !key)}>
            Add
          </button>
        </div>
      </form>
    </div>
  );
}
