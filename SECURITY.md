# Security Policy

BlueDive can see your screen and control your mouse and keyboard, so security reports are taken seriously.

## Supported versions

BlueDive is pre-alpha. Only the latest commit on `main` and the latest release receive security fixes.

## Reporting a vulnerability

**Please do not open a public issue for a security problem.**

Use GitHub's private vulnerability reporting: open the repository's **Security** tab and choose **Report a vulnerability**. Include:

- what the problem is and why it matters,
- steps to reproduce,
- the BlueDive version and Windows version,
- any suggested fix.

You can expect an acknowledgement within a few days and a fix or a clear plan as soon as practical. We will credit you in the release notes unless you prefer to stay anonymous.

## What counts as a security issue

Examples: an API key leaking into a log, file or the web view; the safety gate or the `Esc`-twice stop being bypassed; on-screen text approving its own actions (prompt injection); sending screenshots anywhere other than the configured provider; unsafe handling of the update or install process.

## Handling your API key

BlueDive stores keys only in the Windows Credential Manager. If you think a key was exposed, revoke it in your provider's console immediately, then report the problem here.
