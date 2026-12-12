//go:build dorham_fixture

// Windows libwebrtc gathers the Wi-Fi and Ethernet interfaces and skips a
// localhost candidate. Test TCP TURN over loopback so no LAN listeners,
// public STUN servers or live Dorham sessions are needed for voice tests.
package main

import (
	"github.com/pion/turn/v5"
	"io"
	"log"
	"net"
	"os"
)

func main() {
	const host = "127.0.0.1"
	const realm = "localhost"
	const user = "dorham-fixture"
	secret := os.Getenv("DORHAM_FIXTURE_TURN")
	if len(secret) < 32 {
		log.Fatal("Missing ephemeral fixture secret")
	}
	listener, err := net.Listen("tcp4", host+":38477")
	if err != nil {
		log.Fatal(err)
	}
	defer listener.Close()
	key := turn.GenerateAuthKey(user, realm, secret)
	server, err := turn.NewServer(turn.ServerConfig{
		Realm: realm,
		AuthHandler: func(r *turn.RequestAttributes) (string, []byte, bool) {
			return user, key, r.Username == user && r.Realm == realm
		},
		ListenerConfigs: []turn.ListenerConfig{{
			Listener: listener,
			PermissionHandler: func(client net.Addr, ip net.IP) bool {
				peer, ok := client.(*net.TCPAddr)
				return ok && peer.IP.IsLoopback() && ip.Equal(net.ParseIP(host))
			},
			RelayAddressGenerator: &turn.RelayAddressGeneratorStatic{RelayAddress: net.ParseIP(host), Address: host},
		}},
	})
	if err != nil {
		log.Fatal(err)
	}
	defer server.Close()
	_, _ = io.Copy(io.Discard, os.Stdin)
}
