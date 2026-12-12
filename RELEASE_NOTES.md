## Dango Server
- Terminals, agent sessions, the Software Factory and the iPhone link now run in Dango Server, a background app with its own menu bar icon. Closing Dango no longer ends them: open Dango again and the same terminals and threads go on. You quit the server from its menu bar icon, and it asks first while agents, terminals with agents or orders are running.
- The new "Server" settings page shows since when the server runs, its version and the connected Macs and iPhones, and offers start at login, restart, quit and the log.
- Other devices connect directly over the network, for example through Tailscale or an ssh tunnel, after you paired them once with a six-digit code; every connection is encrypted, and each paired device can be removed.
- Terminal programs now run under "Dango Server", so macOS asks once more for permissions you granted Dango.

## Remote workspaces
- On a host with Dango's server installed, terminals and agents run on the host itself: they go on when the connection drops and are there again when you reconnect. Dango connects directly over the network when it can and over ssh otherwise.
- A Linux server shows on the iPhone through iCloud even while your Mac is off; the Mac pairs it on its own the next time it connects.

## iPhone
- Agents and terminals stay visible and answerable while Dango is closed on the Mac, and "New AI Thread" starts the session on the server.

## Mac
- The settings window grows and shrinks with the interface text size, and its row is now called "Interface".
- Updates download only what changed since one of the last three versions, and the disk image is smaller.
