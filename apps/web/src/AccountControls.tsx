import { SignedInPasswordReset } from './SignedInPasswordReset';
import { t as tr } from './i18n';
import { useEffect, useState, type FormEvent } from 'react';
import type { PublicUser } from '@dorham/contracts';
import { InviteBranding } from './InviteBranding';
import { rememberInviteLanding, rememberRecoveryCodes, PasswordResetGuide } from './RecoverySetup';
import { request } from './api';
import { currentLanguage, LanguagePicker } from './i18n';

export function AccessEntry({ onLogin, error, prepare }: { onLogin: () => Promise<void>; error: (e: unknown) => void; prepare: () => Promise<void> }) {
  const [name, setName] = useState('');
  const [invite, setInvite] = useState(() => new URLSearchParams(location.search).get('invite') || '');
  const [username, setUsername] = useState('');
  const [code, setCode] = useState('');
  const [password, setPassword] = useState('');
  const [busy, setBusy] = useState(false);
  const [recovered, setRecovered] = useState(false);

  async function submit(e: FormEvent, guest: boolean) {
    e.preventDefault();
    setBusy(true);
    try {
      await prepare();
      if (guest) {
        let value = invite.trim();
        try {
          value = new URL(value).searchParams.get('invite') || value;
        } catch {
          /* Raw invitation. */
        }
        const auth = await request('/auth/guest', { displayName: name, code: value, language: currentLanguage() });
        rememberInviteLanding(auth.landing);
        history.replaceState(null, '', location.pathname);
        await onLogin();
      } else {
        await request('/auth/recover', { username, code, password });
        setRecovered(true);
        setPassword('');
        setCode('');
      }
    } catch (e) {
      error(e);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="access-entry">
      <InviteBranding />
      <LanguagePicker />
      <details open={Boolean(new URLSearchParams(location.search).get('invite'))}>
        <summary>{tr("Join as a guest")}</summary>
        <p>{tr("Choose a name and use an invitation. Guests can chat and join permitted voice channels, but cannot upload files.")}</p>
        <form onSubmit={e => { void submit(e, true); }}>
          <label>
            {tr("Guest display name")}
            <input required maxLength={48} value={name} onChange={e => setName(e.target.value)} />
          </label>
          <label>
            {tr("Invite link or code")}
            <input required value={invite} onChange={e => setInvite(e.target.value)} />
          </label>
          <button className="secondary" disabled={busy}>{tr("Continue as guest")}</button>
        </form>
      </details>
      <details>
        <summary>{tr("Forgot password?")}</summary>
        <PasswordResetGuide />
        <p>{tr("Use one of your saved recovery codes. Security questions alone cannot reset a password.")}</p>
        {recovered && <p role="status">{tr("Password recovered. Sign in with your new password.")}</p>}
        <form onSubmit={e => { void submit(e, false); }}>
          <label>
            {tr("Account username")}
            <input required autoComplete="username" value={username} onChange={e => setUsername(e.target.value)} />
          </label>
          <label>
            {tr("Recovery code")}
            <input required autoComplete="off" value={code} onChange={e => setCode(e.target.value)} />
          </label>
          <label>
            {tr("New password")}
            <input
              required
              type="password"
              minLength={8}
              maxLength={128}
              autoComplete="new-password"
              value={password}
              onChange={e => setPassword(e.target.value)}
            />
          </label>
          <button className="secondary" disabled={busy}>{tr("Recover account")}</button>
        </form>
      </details>
    </div>
  );
}

type AuthSession = { id: string; device: string; current: boolean; expiresAt: number };
type AdminAuditEvent = { id: string; created_at: number | string; action: string; target_id: string };

export function AccountControls({ me, refresh, error, logout }: { me: PublicUser; refresh: () => Promise<void>; error: (e: unknown) => void; logout: () => Promise<void> }) {
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [codes, setCodes] = useState<string[]>([]);
  const [question, setQuestion] = useState('What was your favorite school subject?');
  const [answer, setAnswer] = useState('');
  const [sessions, setSessions] = useState<AuthSession[]>([]);
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    void request('/auth/sessions').then(v => setSessions(v.sessions)).catch(error);
  }, []);

  const run = async (fn: () => Promise<unknown>) => {
    try {
      setSaved(false);
      await fn();
      setSaved(true);
    } catch (e) {
      error(e);
    }
  };

  return (
    <section className="account-controls">
      {me.guest ? (
        <details open>
          <summary>{tr("Register this guest account")}</summary>
          <p>{tr("Your messages, memberships and settings stay with the same account.")}</p>
          <form
            onSubmit={e => {
              e.preventDefault();
              void run(async () => {
                await request('/auth/upgrade', { username, password, displayName: me.displayName, language: currentLanguage() });
                const recovery = await request('/auth/recovery-codes', { password });
                rememberRecoveryCodes(me.id, recovery.codes);
                setPassword('');
                await refresh();
              });
            }}
          >
            <label>
              {tr("Username")}
              <input
                required
                minLength={3}
                maxLength={32}
                pattern="[a-zA-Z0-9_]+"
                autoComplete="username"
                value={username}
                onChange={e => setUsername(e.target.value)}
              />
            </label>
            <label>
              {tr("Password")}
              <input
                required
                type="password"
                minLength={8}
                maxLength={128}
                autoComplete="new-password"
                value={password}
                onChange={e => setPassword(e.target.value)}
              />
            </label>
            <button className="secondary">{tr("Register this account")}</button>
          </form>
        </details>
      ) : (
        <details>
          <summary>{tr("Account recovery")}</summary>
          <SignedInPasswordReset error={error} completed={refresh} />
          <PasswordResetGuide />
          <p>{tr("Save one-time codes somewhere safe. Generating a new set invalidates the previous set. Codes are shown only once.")}</p>
          <label>
            {tr("Password to confirm recovery setup")}
            <input
              type="password"
              autoComplete="current-password"
              value={password}
              onChange={e => setPassword(e.target.value)}
            />
          </label>
          <button
            className="secondary"
            disabled={!password}
            onClick={() => {
              void run(async () => {
                const value = await request('/auth/recovery-codes', { password });
                setCodes(value.codes);
                setPassword('');
              });
            }}
          >
            {tr("Generate recovery codes")}
          </button>
          {codes.length > 0 && (
            <div className="recovery-codes">
              <pre dir="ltr">{codes.join('\n')}</pre>
              <button
                className="secondary"
                onClick={() => {
                  const blob = new Blob([codes.join('\n')], { type: 'text/plain' });
                  const url = URL.createObjectURL(blob);
                  const a = document.createElement('a');
                  a.href = url;
                  a.download = 'dorham-recovery-codes.txt';
                  a.click();
                  setTimeout(() => URL.revokeObjectURL(url), 1000);
                }}
              >
                {tr("Save recovery codes")}
              </button>
              <button className="secondary" onClick={() => setCodes([])}>{tr("Hide codes")}</button>
            </div>
          )}
          <h3>{tr("Optional supporting question")}</h3>
          <p>{tr("This question cannot reset your password alone.")}</p>
          <form
            onSubmit={e => {
              e.preventDefault();
              void run(async () => {
                await request('/auth/recovery-question', { password, question, answer });
                setAnswer('');
                setPassword('');
              });
            }}
          >
            <label>
              {tr("Question")}
              <select
                value={
                  ['What was your favorite school subject?', 'What is a memorable personal preference?'].includes(question)
                    ? question
                    : 'custom'
                }
                onChange={e => setQuestion(e.target.value === 'custom' ? '' : e.target.value)}
              >
                <option value="What was your favorite school subject?">
                  {tr("What was your favorite school subject?")}
                </option>
                <option value="What is a memorable personal preference?">
                  {tr("What is a memorable personal preference?")}
                </option>
                <option value="custom">{tr("Custom question")}</option>
              </select>
            </label>
            {![tr("What was your favorite school subject?"), tr("What is a memorable personal preference?")].includes(question) && (
              <label>
                {tr("Custom question")}
                <input required minLength={5} maxLength={200} value={question} onChange={e => setQuestion(e.target.value)} />
              </label>
            )}
            <label>
              {tr("Answer")}
              <input required maxLength={200} autoComplete="off" type="password" value={answer} onChange={e => setAnswer(e.target.value)} />
            </label>
            <button className="secondary" disabled={!password}>{tr("Save supporting question")}</button>
          </form>
        </details>
      )}
      <details>
        <summary>{tr("Signed-in devices")}</summary>
        {sessions.map(s => (
          <div className="device-row" key={s.id}>
            <span dir="auto">
              {s.device}
              <small>
                {s.current ? tr("This device") : tr("Other device")} · {new Date(s.expiresAt).toLocaleDateString(currentLanguage())}
              </small>
            </span>
            <button
              className="secondary"
              onClick={() => {
                void run(async () => {
                  await request('/auth/sessions/revoke', { sessionId: s.id });
                  if (s.current) await logout();
                  else setSessions(old => old.filter(v => v.id !== s.id));
                });
              }}
            >
              {tr("Sign out device")}
            </button>
          </div>
        ))}
        <button
          className="danger-button"
          onClick={() => {
            void run(async () => {
              await request('/auth/sessions/revoke', { all: true });
              await logout();
            });
          }}
        >
          {tr("Sign out all devices")}
        </button>
      </details>
      {saved && <p role="status">{tr("Saved")}</p>}
    </section>
  );
}

export function GlobalAdministration({ error }: { error: (e: unknown) => void }) {
  const [users, setUsers] = useState<PublicUser[]>([]);
  const [audit, setAudit] = useState<AdminAuditEvent[]>([]);
  const [temporary, setTemporary] = useState('');
  const [confirmation, setConfirmation] = useState('');

  const load = async () => {
    const [a, b] = await Promise.all([request('/admin/users'), request('/admin/audit')]);
    setUsers(a.users);
    setAudit(b.events);
  };

  useEffect(() => {
    void load().catch(error);
  }, []);

  const actionLabels = {
    ban: tr("Ban globally"),
    unban: tr("Unban"),
    revoke: tr("Revoke sessions"),
    resetPassword: tr("Temporary password"),
  };

  return (
    <details className="global-admin">
      <summary>{tr("Global administration")}</summary>
      <p>{tr("Account bans and password resets affect the entire instance. The super-admin account is protected.")}</p>
      <label>
        {tr("Confirm target username")}
        <input value={confirmation} onChange={e => setConfirmation(e.target.value)} />
      </label>
      {users.map(u => (
        <div className="admin-user" key={u.id}>
          <strong>
            {u.displayName} <small>@{u.username}</small>
          </strong>
          {u.instanceAdmin ? (
            <span>{tr("Super-admin")}</span>
          ) : (
            <div>
              {(['ban', 'unban', 'revoke', 'resetPassword'] as const)
                .filter(a => !(a === 'resetPassword' && u.guest))
                .map(action => (
                  <button
                    className="secondary"
                    key={action}
                    disabled={confirmation.trim().toLowerCase() !== u.username}
                    onClick={() => {
                      void request(`/admin/users/${u.id}`, { action })
                        .then(async value => {
                          setTemporary(value.temporaryPassword || '');
                          setConfirmation('');
                          await load();
                        })
                        .catch(error);
                    }}
                  >
                    {actionLabels[action]}
                  </button>
                ))}
            </div>
          )}
        </div>
      ))}
      {temporary && (
        <div role="status">
          <p>{tr("Temporary password. Share it privately; the user must change it after signing in.")}</p>
          <code dir="ltr">{temporary}</code>
          <button className="secondary" onClick={() => setTemporary('')}>{tr("Hide password")}</button>
        </div>
      )}
      <h3>{tr("Administration audit")}</h3>
      <div className="audit-log">
        {audit.map(e => (
          <div key={e.id}>
            <time>{new Date(Number(e.created_at)).toLocaleString(currentLanguage())}</time>
            <code dir="ltr">{e.action} · {e.target_id}</code>
          </div>
        ))}
      </div>
    </details>
  );
}

export function TemporaryPassword({ refresh, error }: { refresh: () => Promise<void>; error: (e: unknown) => void }) {
  const [password, setPassword] = useState('');
  return (
    <main className="temporary-password">
      <h1>{tr("Choose a new password")}</h1>
      <p>{tr("Your administrator issued a temporary password. Replace it before continuing.")}</p>
      <form
        onSubmit={e => {
          e.preventDefault();
          void request('/auth/password', { password }).then(refresh).catch(error);
        }}
      >
        <label>
          {tr("New password")}
          <input
            type="password"
            required
            minLength={8}
            maxLength={128}
            autoComplete="new-password"
            value={password}
            onChange={e => setPassword(e.target.value)}
          />
        </label>
        <button className="primary">{tr("Update password")}</button>
      </form>
    </main>
  );
}
