#!/usr/bin/env bash
# Takes two waits out of OpenVPN's sources, before they're built for Leonida.
# Both only decide when it asks the server for its settings, which a server
# answers once it's ready and ignores until then:
#
# - It asks as soon as the connection is secure, not at the next full second.
# - Unanswered, it asks again after 1 second, not 5. MikroTik routers and
#   servers that check logins elsewhere often aren't ready the first time.
#
#   bash scripts/quicken-openvpn.sh path/to/openvpn/src/openvpn
set -euo pipefail

cd "$1"
perl -0pi -e 's/(#define PUSH_REQUEST_INTERVAL) 5\b/$1 1/' common.h
perl -0pi -e '
  s/\nstatic void\ncheck_tls\(struct context \*c\)\n\{/\nstatic void check_connection_established(struct context *c);\n$&/
  and s/(\n\nstatic void\ncheck_tls\(struct context \*c\)\n\{.*?update_time\(\);\n\s*interval_action\(&c->c2\.tmp_int\);\n)/$1            if (c->options.pull && event_timeout_defined(&c->c2.wait_for_connect) && connection_established(c))\n            {\n                check_connection_established(c);\n                context_immediate_reschedule(c);\n            }\n/s
' forward.c

grep -q '#define PUSH_REQUEST_INTERVAL 1$' common.h \
  && [ "$(grep -c 'if (c->options.pull && event_timeout_defined(&c->c2.wait_for_connect)' forward.c)" = 1 ] \
  || { echo "OpenVPN's sources changed, so its waits are still in" >&2; exit 1; }
