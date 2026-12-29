# Security policy

Fixes go to the `main` branch and into the next release. Older releases get none.

Please report a vulnerability in private, with ["Report a
vulnerability"](https://github.com/alexios-angel/plimsoll/security/advisories/new) on the Security page of this
repository, and not in a public issue.

These count as vulnerabilities:

- memory that is read or written outside of its bounds, or other undefined behaviour
- a call that exceeds the limit on time or memory that it was given by far
- a panic that untrusted input can cause

A wrong result is an ordinary, although serious, bug. Please open an issue for it.
