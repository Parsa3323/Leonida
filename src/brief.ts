/**
 * An error as one short line, like "Couldn't connect", instead of everything
 * the system said. The details stay in the logs.
 */
export function brief(e: unknown): string {
  // Plugins can reject with an object instead of an Error.
  const raw = typeof e === "object" && e !== null && !(e instanceof Error) ? ((e as { message?: unknown }).message ?? JSON.stringify(e)) : e;
  let s = String(raw).replace(/^(Error|TypeError):\s*/, "").trim();
  const low = s.toLowerCase();
  // What the network or a library said, in plain words.
  const known: [RegExp, string][] = [
    [/without tls or other encryption/, "This config has no encryption, so it can't connect"],
    [/timed? ?out|deadline/, "Timed out"],
    [/dns|resolve|no such host|name or service not known|nodename/, "Couldn't find the server"],
    [/certificate|tls|ssl|handshake/, "Couldn't connect securely"],
    [/refused|unreachable|reset by peer|error sending request|connection closed|broken pipe|os error|network/, "Couldn't connect"],
    [/permission denied|access is denied|operation not permitted/, "Not allowed by the system"],
  ];
  for (const [re, line] of known) if (re.test(low)) return line;
  // Otherwise its first sentence, which is what Leonida's own errors lead with.
  const end = s.search(/\.\s|\n|:\s/);
  if (end > 0) s = s.slice(0, end);
  s = s.replace(/[.\s]+$/, "");
  if (s.length > 64) s = `${s.slice(0, s.lastIndexOf(" ", 60))}…`;
  return s || "Something went wrong";
}
