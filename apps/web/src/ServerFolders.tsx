import { useMenuBack } from './useMenuBack';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Folder, FolderOpen, FolderPlus, X } from 'lucide-react';
import type { Server } from '@dorham/contracts';
import { assetUrl } from './api';
import { t } from './i18n';

export type ServerFolder = {
  id: string;
  name: string;
  color: string;
  serverIds: string[];
  expanded: boolean;
};

const FOLDERS_KEY = 'dorham.server-folders';
const FOLDER_COLORS = ['#5865f2', '#23a55a', '#f0b232', '#f23f43', '#eb459e', '#00a8fc'];

function loadFolders(): ServerFolder[] {
  try {
    const raw = localStorage.getItem(FOLDERS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (Array.isArray(parsed)) return parsed;
  } catch { /* ignore */ }
  return [];
}

function saveFolders(folders: ServerFolder[]) {
  try {
    localStorage.setItem(FOLDERS_KEY, JSON.stringify(folders));
  } catch { /* ignore */ }
}

export function useServerFolders() {
  const [folders, setFolders] = useState<ServerFolder[]>(loadFolders);

  useEffect(() => {
    saveFolders(folders);
  }, [folders]);

  function toggleFolder(id: string) {
    setFolders(prev => prev.map(f => (f.id === id ? { ...f, expanded: !f.expanded } : f)));
  }

  function createFolder(name: string, serverId: string, color = FOLDER_COLORS[0]) {
    const clean = name.trim() || t('Folder');
    setFolders(prev => [
      ...prev.map(f => ({ ...f, serverIds: f.serverIds.filter(id => id !== serverId) })).filter(f => f.serverIds.length > 0),
      { id: crypto.randomUUID(), name: clean, color, serverIds: [serverId], expanded: true },
    ]);
  }

  function addServerToFolder(folderId: string, serverId: string) {
    setFolders(prev =>
      prev
        .map(f => {
          const without = f.serverIds.filter(id => id !== serverId);
          if (f.id === folderId) return { ...f, serverIds: [...without, serverId], expanded: true };
          return { ...f, serverIds: without };
        })
        .filter(f => f.serverIds.length > 0)
    );
  }

  function removeServerFromFolder(serverId: string) {
    setFolders(prev =>
      prev
        .map(f => ({ ...f, serverIds: f.serverIds.filter(id => id !== serverId) }))
        .filter(f => f.serverIds.length > 0)
    );
  }

  function deleteFolder(folderId: string) {
    setFolders(prev => prev.filter(f => f.id !== folderId));
  }

  return { folders, toggleFolder, createFolder, addServerToFolder, removeServerFromFolder, deleteFolder };
}

export function ServerRailList({
  servers,
  serverId,
  hasUnread,
  onSelect,
}: {
  servers: Server[];
  serverId: string | null;
  hasUnread: (id: string) => boolean;
  onSelect: (id: string) => void;
}) {
  const { folders, toggleFolder, createFolder, addServerToFolder, removeServerFromFolder, deleteFolder } = useServerFolders();
  const [menu, setMenu] = useState<{ server: Server; x: number; y: number } | null>(null);
  const popup = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const [newFolderName, setNewFolderName] = useState('');
  const [creatingFor, setCreatingFor] = useState<string | null>(null);

  useMenuBack(popup, !!menu, () => {
    if (creatingFor) {
      setCreatingFor(null);
    } else {
      setMenu(null);
      trigger.current?.focus();
    }
  });
  useLayoutEffect(() => {
    const node = popup.current;
    if (!node || !menu) return;
    const place = () => {
      node.style.left = Math.max(8, Math.min(menu.x, innerWidth - node.offsetWidth - 8)) + 'px';
      node.style.top = Math.max(8, Math.min(menu.y, innerHeight - node.offsetHeight - 8)) + 'px';
    };
    place();
    if (!creatingFor) node.querySelector('button')?.focus({ preventScroll: true });
    window.addEventListener('resize', place);
    return () => window.removeEventListener('resize', place);
  }, [menu, creatingFor]);
  useEffect(() => {
    if (!menu) return;
    const close = () => { setMenu(null); setCreatingFor(null); };
    window.addEventListener('click', close);
    return () => window.removeEventListener('click', close);
  }, [menu]);

  const serverMap = new Map(servers.map(s => [s.id, s]));
  const inFolder = new Set<string>();
  for (const f of folders) {
    for (const id of f.serverIds) {
      if (serverMap.has(id)) inFolder.add(id);
    }
  }

  function renderServerButton(server: Server) {
    const unread = hasUnread(server.id);
    return (
      <div className="discord-rail-item" key={server.id}>
        <span className={`discord-rail-pill ${serverId === server.id ? 'active' : unread ? 'unread' : ''}`} />
        <button
          type="button"
          title={server.name}
          aria-label={t('Open {name}', { name: server.name })}
          className={`server-icon ${serverId === server.id ? 'selected' : ''}`}
          onClick={() => onSelect(server.id)}
          onContextMenu={e => {
            e.preventDefault();
            trigger.current = e.currentTarget;
            setCreatingFor(null);
            setNewFolderName('');
            setMenu({ server, x: e.clientX, y: e.clientY });
          }}
        >
          {server.icon ? (
            <img crossOrigin="anonymous" src={assetUrl(server.icon)} alt="" />
          ) : (
            server.name
              .split(' ')
              .map(s => s[0])
              .join('')
              .slice(0, 2)
              .toUpperCase()
          )}
          {unread && <i />}
        </button>
      </div>
    );
  }

  return (
    <>
      {folders.map(folder => {
        const members = folder.serverIds.map(id => serverMap.get(id)).filter((s): s is Server => Boolean(s));
        if (members.length === 0) return null;
        const folderUnread = members.some(s => hasUnread(s.id));
        const folderSelected = members.some(s => s.id === serverId);
        return (
          <div key={folder.id} className={`discord-folder ${folder.expanded ? 'expanded' : ''}`}>
            <div className="discord-rail-item">
              <span className={`discord-rail-pill ${!folder.expanded && folderSelected ? 'active' : !folder.expanded && folderUnread ? 'unread' : ''}`} />
              <button
                type="button"
                className="discord-folder-btn"
                title={folder.name}
                aria-label={folder.name}
                aria-expanded={folder.expanded}
                style={{ ['--folder-color' as string]: folder.color }}
                onClick={() => toggleFolder(folder.id)}
              >
                {folder.expanded ? (
                  <FolderOpen size={20} style={{ color: folder.color }} />
                ) : (
                  <span className="discord-folder-mini-grid">
                    {members.slice(0, 4).map(s => (
                      <span key={s.id} className="discord-folder-mini-icon">
                        {s.icon ? <img crossOrigin="anonymous" src={assetUrl(s.icon)} alt="" /> : s.name.slice(0, 1).toUpperCase()}
                      </span>
                    ))}
                  </span>
                )}
              </button>
            </div>
            {folder.expanded && <div className="discord-folder-children">{members.map(renderServerButton)}</div>}
          </div>
        );
      })}

      {servers.filter(s => !inFolder.has(s.id)).map(renderServerButton)}

      {menu && (
        <div
          ref={popup} role="dialog" aria-label={menu.server.name}
          className="discord-context-menu"
          style={{ left: menu.x, top: menu.y }}
          onClick={e => e.stopPropagation()}
        >
          <div className="discord-context-header">
            <span>{menu.server.name}</span>
          </div>
          {creatingFor === menu.server.id ? (
            <form
              className="discord-folder-form"
              onSubmit={e => {
                e.preventDefault();
                createFolder(newFolderName, menu.server.id);
                setNewFolderName('');
                setCreatingFor(null);
                setMenu(null);
              }}
            >
              <input
                autoFocus
                placeholder={t('Folder name')}
                value={newFolderName}
                onChange={e => setNewFolderName(e.target.value)}
                maxLength={24}
              />
              <button type="submit" className="primary">{t('Create')}</button>
              <button type="button" aria-label={t('Cancel')} onClick={() => setCreatingFor(null)}><X size={16} /></button>
            </form>
          ) : (
            <button type="button" onClick={() => setCreatingFor(menu.server.id)}>
              <FolderPlus size={15} /> {t('Create folder')}
            </button>
          )}
          {folders.map(f => (
            <button
              key={f.id}
              type="button"
              onClick={() => {
                addServerToFolder(f.id, menu.server.id);
                setMenu(null);
              }}
            >
              <Folder size={15} style={{ color: f.color }} /> {t('Move to')} {f.name}
            </button>
          ))}
          {inFolder.has(menu.server.id) && (
            <button
              type="button"
              className="danger"
              onClick={() => {
                removeServerFromFolder(menu.server.id);
                setMenu(null);
              }}
            >
              <X size={15} /> {t('Remove from folder')}
            </button>
          )}
          {folders.length > 0 && inFolder.has(menu.server.id) && (
            <button
              type="button"
              className="danger"
              onClick={() => {
                const target = folders.find(f => f.serverIds.includes(menu.server.id));
                if (target) deleteFolder(target.id);
                setMenu(null);
              }}
            >
              <X size={15} /> {t('Ungroup folder')}
            </button>
          )}
        </div>
      )}
    </>
  );
}
