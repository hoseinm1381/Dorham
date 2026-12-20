export function ttsMessage(content: string) {
  const requested = /^\/tts(?:\s|$)/i.test(content.trim());
  return { requested, text: requested ? content.trim().replace(/^\/tts\s*/i, '').trim() : content };
}
export type LocalSpeechVoiceId = string;
export type SpeechVoiceId = LocalSpeechVoiceId | 'plus';
export type SpeechVoiceOption = {
  id: SpeechVoiceId;
  label: string;
  labelFa?: string;
  description?: string;
  descriptionFa?: string;
  badge?: string;
  gender?: 'female' | 'male';
  bilingual?: boolean;
  default?: boolean;
  plus?: boolean;
  previewUrl?: string;
};
export type VoiceTts = { id: string; channelId: string; userId: string; expiresAt: number; messageId?: string; chunkIndex?: number; chunkCount?: number; voice?: SpeechVoiceId };
export type VoiceTtsProgress = VoiceTts & { percent: number; phase: 'queued' | 'preparing' | 'synthesizing' | 'finished' };
