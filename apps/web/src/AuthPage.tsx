import { useState, type FormEvent } from 'react';
import { ArrowRight, Headphones, MessageCircle, MonitorUp, ShieldCheck, Volume2 } from 'lucide-react';
import { AccessEntry } from './AccountControls';
import { request } from './api';
import { currentLanguage, t as tr } from './i18n';
import { rememberRecoveryCodes } from './RecoverySetup';
import { ReleaseActions } from './ReleaseActions';
import { markNewUserUiDefault } from './ui-mode';

export function AuthPage({
  onLogin,
  onError,
  compact,
}: {
  onLogin: () => Promise<void>;
  onError: (error: unknown) => void;
  compact: boolean;
}) {
  const [register, setRegister] = useState(false);
  const [busy, setBusy] = useState(false);
  const [username, setUsername] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [password, setPassword] = useState('');

  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    try {
      const auth = await request(`/auth/${register ? 'register' : 'login'}`, {
        username,
        password,
        ...(register ? { displayName, language: currentLanguage() } : {}),
      });
      if (register) markNewUserUiDefault();
      rememberRecoveryCodes(auth.user.id, auth.recoveryCodes);
      await onLogin();
    } catch (e) {
      onError(e);
    } finally {
      setBusy(false);
    }
  }

  const invite = new URLSearchParams(location.search).has('invite');
  const access = <AccessEntry onLogin={onLogin} error={onError} prepare={async () => {}} />;

  return (
    <div className={compact ? 'auth-page phone-web-auth' : 'auth-page'}>
      <section className="auth-story">
        <div className="brand">
          <img src="./icon.svg" alt="" />
          dorham
          <span>{tr('BETA')}</span>
        </div>
        <div className="story-copy">
          <span className="eyebrow">{tr('GOOD COMPANY. GREAT CONVERSATIONS.')}</span>
          <h1>
            {tr('A little')}
            <br />
            <em>{tr('closer.')}</em>
          </h1>
          <p>
            {tr('Your people, your own space.')}
            <br />
            {tr('Drop in, catch up, and share what’s happening.')}
          </p>
          <div className="orbit-art" aria-hidden="true">
            <div className="orbit one" />
            <div className="orbit two" />
            <div className="orbit three" />
            <div className="orbit center">
              <Volume2 size={48} />
            </div>
            <div className="orbit a">
              <MessageCircle />
            </div>
            <div className="orbit b">
              <MonitorUp />
            </div>
            <div className="orbit c">
              <Headphones />
            </div>
            <div className="orbit-label">
              <i /> {tr('A conversation starts here')}
            </div>
          </div>
        </div>
        <footer>
          <span>
            <ShieldCheck size={15} /> {tr('Your community, on your terms')}
          </span>
          <span>{tr('Text · Voice · Shared screens')}</span>
        </footer>
      </section>

      <section className="auth-form-wrap">
        {invite && access}
        <form
          className="auth-form"
          onSubmit={e => {
            void submit(e);
          }}
        >
          <span className="pill">
            <i /> {tr('A SPACE FOR YOUR PEOPLE')}
          </span>
          <h2>{register ? tr('Make yourself at home.') : tr('Welcome back.')}</h2>
          <p>
            {register
              ? tr('Create an account and find your people.')
              : tr('Good to see you. Pick up where you left off.')}
          </p>
          {register && (
            <label>
              {tr('Display name')}
              <input
                required
                maxLength={48}
                autoComplete="nickname"
                value={displayName}
                onChange={e => setDisplayName(e.target.value)}
                placeholder={tr('What should we call you?')}
              />
            </label>
          )}
          <label>
            {tr('Username')}
            <input
              required
              minLength={3}
              maxLength={32}
              pattern="[a-zA-Z0-9_]+"
              autoComplete="username"
              value={username}
              onChange={e => setUsername(e.target.value)}
              placeholder={tr('Your username')}
            />
          </label>
          <label>
            {tr('Password')}
            <input
              required
              type="password"
              minLength={8}
              maxLength={128}
              autoComplete={register ? 'new-password' : 'current-password'}
              value={password}
              onChange={e => setPassword(e.target.value)}
              placeholder={tr('At least 8 characters')}
            />
          </label>
          <button className="primary" disabled={busy}>
            {busy
              ? tr('Connecting…')
              : register
                ? tr('Create account')
                : tr('Let’s get you in')}
            <ArrowRight size={18} />
          </button>
          <div className="auth-switch">
            {register ? tr('Already part of the conversation?') : tr('New around here?')}{' '}
            <button type="button" onClick={() => setRegister(!register)}>
              {register ? tr('Sign in') : tr('Create an account')}
            </button>
          </div>
          <div className="auth-note">
            <ShieldCheck size={17} />
            <span>
              {tr('No ads. No noise.')}
              <br />
              {tr('Just a place to be together.')}
            </span>
          </div>
        </form>
        {!invite && access}
        <ReleaseActions />
      </section>
    </div>
  );
}
