export type MicrophoneBlock = 'permission' | 'missing' | 'device' | 'unsupported' | 'constraints' | 'unknown';

// Capture failure must not tear down an otherwise healthy receive connection.
export function microphoneBlock(error: unknown): MicrophoneBlock | undefined {
  switch ((error as { name?: string })?.name) {
    case 'NotAllowedError':
    case 'PermissionDeniedError':
    case 'SecurityError': return 'permission';
    case 'NotFoundError':
    case 'DevicesNotFoundError': return 'missing';
    case 'NotReadableError':
    case 'TrackStartError':
    case 'AbortError': return 'device';
    case 'OverconstrainedError':
    case 'ConstraintNotSatisfiedError': return 'constraints';
    case 'MicrophoneUnsupportedError': return 'unsupported';
  }
}
export const listenOnlyNotice = 'Listening only. Microphone unavailable or permission denied. Rejoin to try again.';
