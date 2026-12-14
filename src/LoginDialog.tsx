import { useEffect, type FormEvent } from "react";
import type { Credentials, LoginRequest } from "./api";
import { detectPlatform } from "./TitleBar";

interface Props {
  ask: LoginRequest;
  name: string;
  onCancel: () => void;
  onSubmit: (c: Credentials, save: boolean) => void;
}

/** Asks for what an OpenVPN profile needs before it can connect. */
export default function LoginDialog({ ask, name, onCancel, onSubmit }: Props) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onCancel();
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [onCancel]);

  const submit = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const f = new FormData(e.currentTarget);
    const get = (k: string) => String(f.get(k) ?? "");
    onSubmit(
      { username: get("username"), password: get("password"), key_password: get("key_password") },
      f.has("save"),
    );
  };

  const firstEmpty = !ask.login ? "key" : ask.username ? "password" : "username";

  return (
    // Not a <dialog>: its top layer would cover the right-click menu.
    <div className="backdrop">
      <form className="dialog" role="dialog" aria-modal="true" aria-label={`Sign in to ${name}`} onSubmit={submit} autoComplete="off">
        <h2>
          Sign in to <bdi>{name}</bdi>
        </h2>
        {ask.message && <p className="error">{ask.message}</p>}
        {ask.login && (
          <>
            <label>
              Username
              <input
                className="field"
                name="username"
                defaultValue={ask.username}
                autoFocus={firstEmpty === "username"}
                spellCheck={false}
                required
              />
            </label>
            <label>
              Password
              <input className="field" name="password" type="password" autoFocus={firstEmpty === "password"} required />
            </label>
          </>
        )}
        {ask.key && (
          <label>
            Private key password
            <input className="field" name="key_password" type="password" autoFocus={firstEmpty === "key"} required />
          </label>
        )}
        <label className="check">
          <input type="checkbox" name="save" defaultChecked />
          Save on this {detectPlatform() === "android" ? "phone" : "computer"}
        </label>
        <div className="import-actions">
          <button type="button" className="ghost" onClick={onCancel}>
            Cancel
          </button>
          <button type="submit" className="primary">
            Connect
          </button>
        </div>
      </form>
    </div>
  );
}
