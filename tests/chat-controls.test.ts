import { afterEach, expect, it, vi } from 'vitest';
import { Children, isValidElement, type ReactNode } from 'react';
import { MessageFinder } from '../apps/web/src/MessageFinder';
import { FileComposer } from '../apps/web/src/ExpansionControls';
import { ActivityCenter } from '../apps/web/src/ActivityCenter';

const mocks = vi.hoisted(() => ({
  request: vi.fn(), uploadAttachment: vi.fn(), cancelAttachmentUpload: vi.fn(),
  slots: [] as unknown[], index: 0,
}));
vi.mock('../apps/web/src/api', () => mocks);
vi.mock('../apps/web/src/i18n', () => ({ t: (key: string) => key, formatMessageTime: () => '' }));
vi.mock('../apps/web/src/AndroidNotifications', () => ({}));
vi.mock('../apps/web/src/AndroidDownloadStatus', () => ({}));
vi.mock('../apps/web/src/android-transfer-queue', () => ({}));
vi.mock('../apps/web/src/activity', () => ({ activity: () => ({ recent: [] }), matches: () => true }));
vi.mock('../apps/web/src/useConversationDraft', () => ({ draftStore: () => ({ pending: () => [] }) }));
vi.mock('../apps/web/src/transfers', () => ({ record: vi.fn() }));
vi.mock('../apps/web/src/AttachmentMedia', () => ({ AttachmentCard: vi.fn() }));
vi.mock('../apps/web/src/UploadAllowance', () => ({ UploadAllowance: vi.fn() }));
vi.mock('../apps/web/src/file-drop', () => ({ useChatFileDrop: () => false }));
vi.mock('../apps/web/src/offline-storage', () => ({ subscribeStorage: vi.fn(), storageScope: () => 'user' }));
// Retain hook values across explicit renders to test the handlers without mounting a WebView.
vi.mock('react', async importOriginal => ({
  ...await importOriginal<typeof import('react')>(),
  useEffect: () => {},
  useRef: (current: unknown) => mocks.slots[mocks.index++] ??= { current },
  useState: (initial: unknown) => {
    const i = mocks.index++;
    if (!(i in mocks.slots)) mocks.slots[i] = initial;
    return [mocks.slots[i], (value: unknown) => {
      mocks.slots[i] = typeof value === 'function' ? value(mocks.slots[i]) : value;
    }];
  },
}));

afterEach(() => {
  mocks.index = mocks.slots.length = 0;
  vi.resetAllMocks();
  vi.unstubAllGlobals();
});

function controls(tree: ReactNode, tag: string) {
  const found: { children?: ReactNode; onClick?: () => void; onChange?: (e: unknown) => void; onSubmit?: (e: unknown) => void }[] = [];
  function visit(node: ReactNode) {
    if (!isValidElement<typeof found[number]>(node)) return;
    if (node.type === tag) found.push(node.props);
    Children.forEach(node.props.children, visit);
  }
  visit(tree);
  return found;
}

it('allows dismissal in Transfers after the channel disappears', () => {
  const dismissMessage = vi.fn();
  Object.assign(mocks, { serverUrl: () => 'home' });
  const tree = ActivityCenter({
    page: 'Transfers', snapshot: { channels: [], users: [], servers: [], dms: [], me: { id: 'me' } },
    failedMessages: [{ conversationId: 'gone', content: 'unsent', requestId: 'lost', state: 'failed' }],
    dismissMessage,
  } as unknown as Parameters<typeof ActivityCenter>[0]);
  controls(tree, 'button').find(b => b.children === 'Dismiss')?.onClick?.();
  expect(dismissMessage).toHaveBeenCalledWith('lost');
});

it('drops both old search results and the old pagination cursor after a new search fails', async () => {
  function render() {
    mocks.index = 0;
    return MessageFinder({ initial: 'search', conversation: 'cv', channels: new Map(), canPin: false, open: vi.fn() });
  }
  async function submit(value: string) {
    controls(render(), 'input')[0].onChange!({ target: { value } });
    controls(render(), 'form')[0].onSubmit!({ preventDefault: vi.fn() });
    await Promise.resolve();
  }
  mocks.request.mockResolvedValueOnce({ messages: [{ id: 'm', content: 'first', author: { displayName: 'A' } }],
    cursor: { before: 12, beforeId: 'm' } }).mockRejectedValueOnce(new Error('offline'));
  await submit('first');
  expect(controls(render(), 'li')).toHaveLength(1);
  expect(controls(render(), 'button').some(b => b.children === 'Search older messages')).toBe(true);
  await submit('second');
  expect(controls(render(), 'li')).toHaveLength(0);
  expect(controls(render(), 'button').some(b => b.children === 'Search older messages')).toBe(false);
});

it('advances to the next attachment when the first reservation is rejected', async () => {
  vi.stubGlobal('window', new EventTarget());
  const error = vi.fn(), change = vi.fn();
  mocks.uploadAttachment.mockRejectedValueOnce({ status: 413 }).mockResolvedValueOnce({ id: 'ok' });
  const tree = FileComposer({ conversationId: 'cv', files: [], change, error });
  const files = [new File(['large'], 'first'), new File(['x'], 'second')];
  controls(tree, 'input')[0].onChange!({ currentTarget: { files, value: '' } });
  await vi.waitFor(() => expect(change).toHaveBeenCalledOnce());
  expect(error).toHaveBeenCalledOnce();
  expect(mocks.cancelAttachmentUpload).toHaveBeenCalledOnce();
  expect(mocks.uploadAttachment.mock.calls.map(call => call[0].name)).toEqual(['first', 'second']);
});
