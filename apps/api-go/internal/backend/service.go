package backend

import (
	"regexp"
	"strings"
)

// Service is the application domain layer. Every mutation and authorization
// decision uses the caller's serialized database transaction; nothing here
// caches membership, permissions or notification audiences across commits.
type Service struct {
	MusicEnabled   bool
	DB             *DB
	C              Config
	Notify         func(string, any)
	OnTTS          func(string, M)
	OnMessage      func(*DB, M)
	DirectCallBusy func(string) bool
	cloudflareTurn *CloudflareTurn
}

func NewService(db *DB, c Config) *Service {
	s := &Service{DB: db, C: c, Notify: func(string, any) {}}
	if c.CloudflareTurnKeyID != "" {
		s.cloudflareTurn = NewCloudflareTurn(c.CloudflareTurnKeyID, c.CloudflareTurnAPIToken)
	}
	return s
}
func PublicUser(u M) M {
	if u["deleted_at"] != nil {
		return deletedAccountView(Str(u, "id"))
	}
	p := M{"id": u["id"], "username": u["username"], "displayName": u["display_name"], "bio": u["bio"], "avatar": u["avatar"], "status": u["status"], "instanceAdmin": B(u["instance_admin"]), "guest": B(u["guest"]), "banned": B(u["banned"]), "mustChangePassword": B(u["must_change_password"])}
	if lang := S(u["language"]); lang == "fa-IR" || lang == "en-US" {
		p["language"] = lang
	}
	for _, field := range [][2]string{{"rankBadge", "rank_badge"}, {"profileFrame", "profile_frame"}, {"profileBanner", "profile_banner"}, {"profileAccent", "profile_accent"}, {"profileBadge", "profile_badge"}, {"profileBadge", "profile_badge_award"}, {"avatar", "catalog_avatar"}} {
		if value := Str(u, field[1]); value != "" {
			p[field[0]] = value
		}
	}
	return p
}

var requestUUID = regexp.MustCompile(`(?i)^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`)

func (s *Service) Mutate(uid, rid, operation string, payload any, fn func(*DB) any) any {
	Check(requestUUID.MatchString(rid), 400, "VALIDATION", "Invalid request identifier.")
	// Store the existing Node wire hash so a Go-created receipt also survives a
	// rollback to the preserved TypeScript runtime. Accept early Go hashes too.
	fingerprint := Hash(serviceLegacyJSON(operation, payload))
	return s.DB.Tx(func(tx *DB) any {
		Check(tx.One("SELECT id FROM users WHERE id=? AND banned=0 AND deleted_at IS NULL", uid) != nil, 403, "FORBIDDEN", "Account access is unavailable.")
		if old := tx.One("SELECT * FROM mutations WHERE user_id=? AND request_id=?", uid, rid); old != nil {
			compatible := S(old["fingerprint"]) == fingerprint || S(old["fingerprint"]) == Hash(JSON(payload))
			Check(S(old["operation"]) == operation && compatible, 409, "IDEMPOTENCY_CONFLICT", "Request identifier was already used with different input.")
			return Parse(S(old["response"]))
		}
		result := fn(tx)
		tx.Run("INSERT INTO mutations(user_id,request_id,operation,fingerprint,response,created_at) VALUES(?,?,?,?,?,?)", uid, rid, operation, fingerprint, JSON(result), Now())
		return result
	})
}

var permissionNames = []string{"view", "write", "speak", "share", "manageChannels", "manageMembers", "moderate", "createInvites"}
var roleRank = map[string]int{"member": 0, "moderator": 1, "administrator": 2, "owner": 3}

func BasePermissions(role string) M {
	return M{"view": true, "write": true, "speak": true, "share": true, "manageChannels": roleRank[role] >= 2, "manageMembers": roleRank[role] >= 1, "moderate": roleRank[role] >= 1, "createInvites": true}
}
func CanManage(actor, target string) bool { return roleRank[actor] > roleRank[target] }
func CanMoveMember(actor, target string) bool {
	return target != "owner" && (CanManage(actor, target) || (actor == target && (actor == "administrator" || actor == "moderator")))
}
func ResolveCustomPermissions(role string, assigned []M, channel ...M) M {
	p := BasePermissions(role)
	if role == "owner" {
		return p
	}
	for _, k := range permissionNames {
		allowed, denied := false, false
		for _, r := range assigned {
			if v, ok := r[k]; ok {
				if B(v) {
					allowed = true
				} else {
					denied = true
				}
			}
		}
		if denied {
			p[k] = false
		} else if allowed {
			p[k] = true
		}
	}
	if len(channel) > 0 {
		for k, v := range channel[0] {
			p[k] = v
		}
	}
	return p
}
func (s *Service) AssignedRoles(tx *DB, uid, server string) []M {
	out := []M{}
	for _, r := range tx.All("SELECT r.* FROM custom_roles r JOIN member_roles mr ON mr.role_id=r.id AND mr.server_id=r.server_id WHERE mr.user_id=? AND r.server_id=? ORDER BY r.name", uid, server) {
		out = append(out, M{"id": r["id"], "serverId": r["server_id"], "name": r["name"], "color": r["color"], "permissions": Parse(S(r["permissions"]))})
	}
	return out
}
func (s *Service) assignedPermissions(tx *DB, uid, server string) []M {
	out := []M{}
	for _, r := range s.AssignedRoles(tx, uid, server) {
		out = append(out, Obj(r["permissions"]))
	}
	return out
}
func (s *Service) MemberPermissions(tx *DB, role, uid, server string) M {
	p := ResolveCustomPermissions(role, s.assignedPermissions(tx, uid, server))
	if role != "owner" && !B(tx.One("SELECT allow_member_invites FROM servers WHERE id=?", server)["allow_member_invites"]) {
		p["createInvites"] = false
	}
	if B(tx.One("SELECT guest FROM users WHERE id=?", uid)["guest"]) {
		p["manageChannels"] = false
		p["manageMembers"] = false
		p["moderate"] = false
	}
	if role != "owner" && N(tx.One("SELECT expires_at AS timeout_until FROM server_timeouts WHERE server_id=? AND user_id=?", server, uid)["timeout_until"]) > Now() {
		for _, k := range permissionNames {
			if k != "view" {
				p[k] = false
			}
		}
	}
	return p
}
func (s *Service) Member(tx *DB, uid, server string, permission ...string) M {
	a := tx.One("SELECT * FROM users WHERE id=? AND banned=0", uid)
	Check(a != nil, 403, "FORBIDDEN", "Account access is unavailable.")
	Check(tx.One("SELECT user_id FROM server_bans WHERE server_id=? AND user_id=?", server, uid) == nil, 403, "SERVER_BANNED", "You are banned from this server.")
	if B(a["instance_admin"]) {
		Check(tx.One("SELECT id FROM servers WHERE id=?", server) != nil, 404, "NOT_FOUND", "Server not found.")
		return M{"server_id": server, "user_id": uid, "role": "owner", "globalAdmin": true}
	}
	p := ""
	if len(permission) > 0 {
		p = permission[0]
	}
	if B(a["guest"]) {
		Check(p != "manageChannels" && p != "manageMembers" && p != "moderate", 403, "GUEST_ACCOUNT", "Register before using administration controls.")
		Check(B(tx.One("SELECT allow_guests FROM servers WHERE id=?", server)["allow_guests"]), 403, "GUESTS_DISABLED", "This server does not allow guests.")
	}
	m := tx.One("SELECT m.*,(SELECT expires_at FROM server_timeouts t WHERE t.server_id=m.server_id AND t.user_id=m.user_id) AS timeout_until FROM members m WHERE m.server_id=? AND m.user_id=?", server, uid)
	Check(m != nil, 403, "FORBIDDEN", "You do not have permission.")
	if p != "" {
		Check(B(s.MemberPermissions(tx, S(m["role"]), uid, server)[p]), 403, "FORBIDDEN", "You do not have permission.")
	}
	return m
}
func (s *Service) Authority(tx *DB, m M) string {
	role := S(m["role"])
	if role != "member" {
		return role
	}
	p := ResolveCustomPermissions(role, s.assignedPermissions(tx, S(m["user_id"]), S(m["server_id"])))
	if B(p["moderate"]) || B(p["manageMembers"]) {
		return "moderator"
	}
	return "member"
}

// Attempt catches authorization failures locally just as the reference service's
// try/catch does. SQL failures must still abort the surrounding transaction.
func serviceAttempt(fn func()) (err any) { defer func() { err = recover() }(); fn(); return nil }
func (s *Service) Channel(tx *DB, uid, id string, permission ...string) M {
	p := "view"
	if len(permission) > 0 {
		p = permission[0]
	}
	ch := tx.One("SELECT * FROM channels WHERE id=?", id)
	Check(ch != nil, 404, "NOT_FOUND", "Channel not found.")
	server := S(ch["server_id"])
	m := s.Member(tx, uid, server)
	role := S(m["role"])
	override := tx.One("SELECT permissions FROM channel_overrides WHERE channel_id=? AND role=?", id, role)
	ov := M{}
	if override != nil {
		ov = Obj(Parse(S(override["permissions"])))
	}
	permissions := ResolveCustomPermissions(role, s.assignedPermissions(tx, uid, server), ov)
	if B(tx.One("SELECT guest FROM users WHERE id=?", uid)["guest"]) {
		permissions["manageChannels"] = false
		permissions["manageMembers"] = false
		permissions["moderate"] = false
	}
	if role != "owner" && !B(tx.One("SELECT allow_member_invites FROM servers WHERE id=?", server)["allow_member_invites"]) {
		permissions["createInvites"] = false
	}
	if r := tx.One("SELECT sharing_allowed FROM voice_restrictions WHERE channel_id=? AND user_id=?", id, uid); r != nil && !B(r["sharing_allowed"]) {
		permissions["share"] = false
	}
	if S(ch["kind"]) == "voice" && role != "owner" {
		required := tx.All("SELECT tag_id FROM channel_tags WHERE channel_id=?", id)
		if len(required) > 0 {
			assigned := map[string]bool{}
			for _, r := range tx.All("SELECT tag_id FROM user_tags WHERE user_id=?", uid) {
				assigned[S(r["tag_id"])] = true
			}
			allowed := S(ch["tag_mode"]) == "ALL"
			for _, r := range required {
				has := assigned[S(r["tag_id"])]
				if S(ch["tag_mode"]) == "ALL" {
					allowed = allowed && has
				} else {
					allowed = allowed || has
				}
			}
			Check(allowed, 403, "TAG_REQUIRED", "This voice channel requires an assigned tag.")
		}
	}
	timeout := N(m["timeout_until"])
	if timeout > Now() {
		Check(p == "view", 403, "TIMED_OUT", "You are timed out in this server.")
		for _, k := range permissionNames {
			if k != "view" {
				permissions[k] = false
			}
		}
	}
	Check(B(permissions["view"]) && B(permissions[p]), 403, "FORBIDDEN", "Channel permission denied.")
	return Merge(ch, M{"role": role, "permissions": permissions, "timeoutUntil": timeout})
}
func (s *Service) AllowDirectMessage(tx *DB, uid, other string) {
	Check(tx.One("SELECT id FROM users WHERE id=? AND deleted_at IS NOT NULL", other) == nil, 403, "ACCOUNT_DELETED", "This direct conversation is read-only because the other account was deleted.")
	Check(tx.One("SELECT user_id FROM user_blocks WHERE (user_id=? AND blocked_id=?) OR (user_id=? AND blocked_id=?)", uid, other, other, uid) == nil, 403, "DM_BLOCKED", "Direct messaging is blocked between these accounts.")
	if tx.One("SELECT id FROM users WHERE id IN (?,?) AND guest=1", uid, other) != nil {
		Check(tx.One("SELECT a.server_id FROM members a JOIN members b ON a.server_id=b.server_id JOIN servers s ON s.id=a.server_id WHERE a.user_id=? AND b.user_id=? AND s.allow_guests=1", uid, other) != nil, 403, "GUEST_DM", "Guests can message only people in a shared guest-enabled server.")
	}
}
func (s *Service) Conversation(tx *DB, uid, id string, write ...bool) M {
	cv := tx.One("SELECT * FROM conversations WHERE id=?", id)
	Check(cv != nil, 404, "NOT_FOUND", "Conversation not found.")
	w := len(write) > 0 && write[0]
	if S(cv["kind"]) == "dm" {
		Check(tx.One("SELECT user_id FROM dm_members WHERE conversation_id=? AND user_id=?", id, uid) != nil, 403, "FORBIDDEN", "Private conversation.")
		if w {
			if other := tx.One("SELECT user_id FROM dm_members WHERE conversation_id=? AND user_id<>?", id, uid); other != nil {
				s.AllowDirectMessage(tx, uid, S(other["user_id"]))
			}
		}
	} else {
		ch := tx.One("SELECT id FROM channels WHERE conversation_id=?", id)
		Check(ch != nil, 404, "NOT_FOUND", "Channel not found.")
		p := "view"
		if w {
			p = "write"
		}
		s.Channel(tx, uid, S(ch["id"]), p)
	}
	return cv
}

type channelViewMeta struct {
	id, serverID, kind, tagMode string
	requiredTags                []string
	overrides                   map[string]M
}

// channelViewBatch evaluates s.Channel(tx, uid, chID, "view") across many viewers and
// channels using a constant number of batched queries instead of O(viewers * channels)
// round-trips under the global DB mutex.
type channelViewBatch struct {
	admins      map[string]bool
	banned      map[string]bool
	channels    map[string]*channelViewMeta
	members     map[string]string          // serverID + "\x00" + uid -> role
	customPerms map[string][]M             // serverID + "\x00" + uid -> ordered custom role perms
	userTags    map[string]map[string]bool // uid -> tagID -> true
	timeouts    map[string]int64           // serverID + "\x00" + uid -> expires_at
	shareDenied map[string]bool            // channelID + "\x00" + uid -> sharing_allowed == 0
}

func newChannelViewBatch(tx *DB, channelIDs, userIDs []string, includeShare ...bool) *channelViewBatch {
	withShare := len(includeShare) > 0 && includeShare[0]
	b := &channelViewBatch{
		admins: map[string]bool{}, banned: map[string]bool{},
		channels:    map[string]*channelViewMeta{},
		members:     map[string]string{},
		customPerms: map[string][]M{},
		userTags:    map[string]map[string]bool{},
		timeouts:    map[string]int64{},
		shareDenied: map[string]bool{},
	}
	chIDs := serviceUnique(channelIDs)
	uIDs := serviceUnique(userIDs)
	if len(chIDs) == 0 || len(uIDs) == 0 {
		return b
	}

	serverSet := map[string]bool{}
	serverIDs := []string{}
	needTags := false
	for _, chunk := range batchStrings(chIDs, 200) {
		args := stringArgs(chunk)
		in := servicePlaceholders(len(args))
		for _, row := range tx.All("SELECT id,server_id,kind,tag_mode FROM channels WHERE id IN ("+in+")", args...) {
			id := S(row["id"])
			srv := S(row["server_id"])
			b.channels[id] = &channelViewMeta{
				id:        id,
				serverID:  srv,
				kind:      S(row["kind"]),
				tagMode:   S(row["tag_mode"]),
				overrides: map[string]M{},
			}
			if !serverSet[srv] {
				serverSet[srv] = true
				serverIDs = append(serverIDs, srv)
			}
		}
		for _, row := range tx.All("SELECT channel_id,role,permissions FROM channel_overrides WHERE channel_id IN ("+in+")", args...) {
			if meta := b.channels[S(row["channel_id"])]; meta != nil {
				meta.overrides[S(row["role"])] = Obj(Parse(S(row["permissions"])))
			}
		}
		for _, row := range tx.All("SELECT channel_id,tag_id FROM channel_tags WHERE channel_id IN ("+in+")", args...) {
			if meta := b.channels[S(row["channel_id"])]; meta != nil {
				meta.requiredTags = append(meta.requiredTags, S(row["tag_id"]))
				if meta.kind == "voice" {
					needTags = true
				}
			}
		}
	}
	if len(serverIDs) == 0 {
		return b
	}

	srvArgs := stringArgs(serverIDs)
	srvIn := servicePlaceholders(len(srvArgs))
	for _, uChunk := range batchStrings(uIDs, 200) {
		uArgs := stringArgs(uChunk)
		uIn := servicePlaceholders(len(uArgs))
		combined := append(append([]any{}, srvArgs...), uArgs...)
		for _, row := range tx.All("SELECT id FROM users WHERE instance_admin=1 AND banned=0 AND id IN ("+uIn+")", uArgs...) {
			b.admins[Str(row, "id")] = true
		}
		for _, row := range tx.All("SELECT server_id,user_id FROM server_bans WHERE server_id IN ("+srvIn+") AND user_id IN ("+uIn+")", combined...) {
			b.banned[Str(row, "server_id")+"\x00"+Str(row, "user_id")] = true
		}
		for _, row := range tx.All("SELECT m.server_id,m.user_id,m.role FROM members m JOIN servers s ON s.id=m.server_id JOIN users u ON u.id=m.user_id WHERE u.banned=0 AND (u.guest=0 OR s.allow_guests=1) AND m.server_id IN ("+srvIn+") AND m.user_id IN ("+uIn+")", combined...) {
			b.members[S(row["server_id"])+"\x00"+S(row["user_id"])] = S(row["role"])
		}
		for _, row := range tx.All("SELECT mr.server_id,mr.user_id,r.permissions FROM member_roles mr JOIN custom_roles r ON r.id=mr.role_id WHERE mr.server_id IN ("+srvIn+") AND mr.user_id IN ("+uIn+") ORDER BY r.id", combined...) {
			key := S(row["server_id"]) + "\x00" + S(row["user_id"])
			b.customPerms[key] = append(b.customPerms[key], Obj(Parse(S(row["permissions"]))))
		}
		if needTags {
			for _, row := range tx.All("SELECT user_id,tag_id FROM user_tags WHERE user_id IN ("+uIn+")", uArgs...) {
				uid := S(row["user_id"])
				if b.userTags[uid] == nil {
					b.userTags[uid] = map[string]bool{}
				}
				b.userTags[uid][S(row["tag_id"])] = true
			}
		}
		if withShare {
			for _, row := range tx.All("SELECT server_id,user_id,expires_at FROM server_timeouts WHERE server_id IN ("+srvIn+") AND user_id IN ("+uIn+")", combined...) {
				b.timeouts[S(row["server_id"])+"\x00"+S(row["user_id"])] = N(row["expires_at"])
			}
		}
	}
	if withShare {
		for _, chunk := range batchStrings(chIDs, 200) {
			args := stringArgs(chunk)
			in := servicePlaceholders(len(args))
			for _, row := range tx.All("SELECT channel_id,user_id,sharing_allowed FROM voice_restrictions WHERE channel_id IN ("+in+")", args...) {
				if !B(row["sharing_allowed"]) {
					b.shareDenied[S(row["channel_id"])+"\x00"+S(row["user_id"])] = true
				}
			}
		}
	}
	return b
}

func (b *channelViewBatch) resolve(uid, channelID string) (M, *channelViewMeta, bool) {
	meta := b.channels[channelID]
	if meta == nil {
		return nil, nil, false
	}
	key := meta.serverID + "\x00" + uid
	if b.banned[key] {
		return nil, nil, false
	}
	if b.admins[uid] {
		return BasePermissions("owner"), meta, true
	}
	role, ok := b.members[key]
	if !ok {
		return nil, nil, false
	}
	if meta.kind == "voice" && role != "owner" && len(meta.requiredTags) > 0 {
		assigned := b.userTags[uid]
		allowed := meta.tagMode == "ALL"
		for _, tag := range meta.requiredTags {
			has := assigned[tag]
			if meta.tagMode == "ALL" {
				allowed = allowed && has
			} else {
				allowed = allowed || has
			}
		}
		if !allowed {
			return nil, nil, false
		}
	}
	ov := meta.overrides[role]
	if ov == nil {
		ov = M{}
	}
	return ResolveCustomPermissions(role, b.customPerms[key], ov), meta, true
}

func (b *channelViewBatch) canView(uid, channelID string) bool {
	permissions, _, ok := b.resolve(uid, channelID)
	return ok && B(permissions["view"])
}

func (b *channelViewBatch) canShare(uid, channelID string, now int64) bool {
	permissions, meta, ok := b.resolve(uid, channelID)
	if !ok || !B(permissions["view"]) || !B(permissions["share"]) {
		return false
	}
	if b.shareDenied[channelID+"\x00"+uid] {
		return false
	}
	if b.timeouts[meta.serverID+"\x00"+uid] > now {
		return false
	}
	return true
}

func batchStrings(items []string, size int) [][]string {
	if len(items) == 0 {
		return nil
	}
	out := make([][]string, 0, (len(items)+size-1)/size)
	for i := 0; i < len(items); i += size {
		end := min(i+size, len(items))
		out = append(out, items[i:end])
	}
	return out
}

func stringArgs(items []string) []any {
	args := make([]any, len(items))
	for i, v := range items {
		args[i] = v
	}
	return args
}

func activeAudienceUsers(tx *DB, userIDs []string) map[string]bool {
	active := make(map[string]bool, len(userIDs))
	for _, chunk := range batchStrings(serviceUnique(userIDs), 200) {
		args := stringArgs(chunk)
		in := servicePlaceholders(len(args))
		for _, row := range tx.All("SELECT id,must_change_password FROM users WHERE id IN ("+in+") AND banned=0", args...) {
			if !B(row["must_change_password"]) {
				active[S(row["id"])] = true
			}
		}
	}
	return active
}

func (s *Service) ConversationAudience(viewers []M, id string, writer ...string) []string {
	return s.DB.Tx(func(tx *DB) any {
		tx = tx.Snapshot()
		if len(writer) > 0 && writer[0] != "" {
			s.Conversation(tx, writer[0], id, true)
		}
		if len(viewers) == 0 {
			return []string{}
		}
		cv := tx.One("SELECT kind FROM conversations WHERE id=?", id)
		if cv == nil {
			return []string{}
		}
		out := []string{}
		if S(cv["kind"]) == "dm" {
			participants := []string{}
			inDM := map[string]bool{}
			for _, row := range tx.All("SELECT user_id FROM dm_members WHERE conversation_id=?", id) {
				uid := S(row["user_id"])
				inDM[uid] = true
				participants = append(participants, uid)
			}
			if len(participants) == 0 {
				return out
			}
			active := activeAudienceUsers(tx, participants)
			for _, v := range viewers {
				uid := S(v["userId"])
				if inDM[uid] && active[uid] {
					out = append(out, S(v["socketId"]))
				}
			}
			return out
		}
		ch := tx.One("SELECT id FROM channels WHERE conversation_id=?", id)
		if ch == nil {
			return out
		}
		chID := S(ch["id"])
		uids := make([]string, 0, len(viewers))
		for _, v := range viewers {
			uids = append(uids, S(v["userId"]))
		}
		active := activeAudienceUsers(tx, uids)
		activeIDs := make([]string, 0, len(active))
		for uid := range active {
			activeIDs = append(activeIDs, uid)
		}
		batch := newChannelViewBatch(tx, []string{chID}, activeIDs)
		allowed := make(map[string]bool, len(activeIDs))
		for _, uid := range activeIDs {
			allowed[uid] = batch.canView(uid, chID)
		}
		for _, v := range viewers {
			if allowed[S(v["userId"])] {
				out = append(out, S(v["socketId"]))
			}
		}
		return out
	}).([]string)
}

func serviceResult(v any) M           { return Obj(v) }
func servicePayload(base M, body M) M { return Merge(base, body) }
func serviceBoolInt(v bool) int {
	if v {
		return 1
	}
	return 0
}
func serviceNullString(v string) any {
	if v == "" {
		return nil
	}
	return v
}
func serviceStrings(v any) []string {
	out := []string{}
	switch a := v.(type) {
	case []string:
		return a
	case []any:
		for _, x := range a {
			out = append(out, S(x))
		}
	}
	return out
}
func serviceUnique(values []string) []string {
	seen := map[string]bool{}
	out := []string{}
	for _, v := range values {
		if !seen[v] {
			seen[v] = true
			out = append(out, v)
		}
	}
	return out
}
func serviceIn(value string, values ...string) bool {
	for _, v := range values {
		if value == v {
			return true
		}
	}
	return false
}
func servicePlaceholders(n int) string {
	if n == 0 {
		return ""
	}
	return strings.TrimSuffix(strings.Repeat("?,", n), ",")
}
