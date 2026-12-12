import { LaunchStatus } from './LaunchStatus';
import { initializeAppearance } from './Appearance';
import { ReleaseProvider } from './ReleaseProvider';
import React from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import './style.css';
import './persian.css';
import './usability.css';
import './phone-web.css';
import './discord-ui.css';
import { Capacitor } from '@capacitor/core';
import { preventFileNavigation } from './file-drop';

initializeAppearance();
if (Capacitor.getPlatform() !== 'android') {
  window.addEventListener('dragover', preventFileNavigation);
  window.addEventListener('drop', preventFileNavigation);
}
createRoot(document.getElementById('root')!).render(<React.StrictMode><ReleaseProvider><App /><LaunchStatus /></ReleaseProvider></React.StrictMode>);
if (import.meta.env.PROD && !window.desktop && !Capacitor.isNativePlatform() && 'serviceWorker' in navigator && location.protocol.startsWith('http')) void navigator.serviceWorker.register('./sw.js');
