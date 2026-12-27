import path from 'node:path';

export interface TestBackendConfig {
  dataDir: string;
  databaseUrl: string;
  host: string;
  port: number;
  publicUrl: string;
  origins: string[];
  secure: boolean;
  production: boolean;
  bootstrapSecret: string;
  registrationOpen: boolean;
  maxUsers: number;
  maxOnline: number;
  maxVoice: number;
  roomShares: number;
  globalShares: number;
  retentionDays: number;
  maxMessages: number;
  maxDatabaseMiB: number;
  maxAvatarsMiB: number;
  stunUrls: string[];
  turnUrls: string[];
  turnUsername: string;
  turnPassword: string;
  turnSecret: string;
  cloudflareTurnKeyId: string;
  cloudflareTurnApiToken: string;
  mediaTransport: 'mesh' | 'livekit';
  livekitUrl: string;
  livekitApiUrl: string;
  livekitKey: string;
  livekitSecret: string;
  screenMaxBitrate: number;
  screenMaxFrameRate: number;
  standardShareSlots: number;
  trustedProxies: string[];
  guestsEnabled: boolean;
  maxGuests: number;
  attachmentDir: string;
  attachmentBudgetMiB: number;
  uploadReserveMiB: number;
  uploadConcurrency: number;
  uploadSoftMiB: number;
  uploadHardMiB: number;
  uploadSmallMiB: number;
  mediaAdmissionSecret: string;
  ttsIdleSeconds: number;
  ttsAudioCacheMiB: number;
}

export function config(overrides: Partial<TestBackendConfig> = {}): TestBackendConfig {
  const dataDir = overrides.dataDir || path.resolve('data');
  return {
    dataDir,
    databaseUrl: '',
    host: '127.0.0.1',
    port: 3001,
    publicUrl: 'http://127.0.0.1:3001',
    origins: ['http://127.0.0.1:3001', 'http://localhost:5173', 'dorham://app'],
    secure: false,
    production: false,
    bootstrapSecret: 'test-bootstrap-secret',
    registrationOpen: true,
    maxUsers: 100,
    maxOnline: 100,
    maxVoice: 24,
    roomShares: 0,
    globalShares: 0,
    retentionDays: 90,
    maxMessages: 250000,
    maxDatabaseMiB: 256,
    maxAvatarsMiB: 64,
    stunUrls: [],
    turnUrls: [],
    turnUsername: '',
    turnPassword: '',
    turnSecret: '',
    cloudflareTurnKeyId: '',
    cloudflareTurnApiToken: '',
    mediaTransport: 'mesh',
    livekitUrl: '',
    livekitApiUrl: '',
    livekitKey: '',
    livekitSecret: '',
    screenMaxBitrate: 1500000,
    screenMaxFrameRate: 30,
    standardShareSlots: 2,
    trustedProxies: [],
    guestsEnabled: false,
    maxGuests: 16,
    attachmentDir: path.join(dataDir, 'attachments'),
    attachmentBudgetMiB: 256,
    uploadReserveMiB: 64,
    uploadConcurrency: 2,
    uploadSoftMiB: 250,
    uploadHardMiB: 300,
    uploadSmallMiB: 8,
    mediaAdmissionSecret: '',
    ttsIdleSeconds: 30,
    ttsAudioCacheMiB: 16,
    ...overrides,
  };
}
