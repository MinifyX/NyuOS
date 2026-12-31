# Kernel: Network

The network has three layers. At the bottom is the driver of the card. In the middle is the package `netz`, which knows the protocols. At the top, programs get sockets the way they know them from Windows.

```text
Program
ws2_32                     Windows library for sockets
network.rs, network/afd    sockets and waiting in the kernel
os/netz                    TCP, UDP, IP, DNS, firewall
virtio/net or intel        network card
```

## os/netz: network without hardware

`netz` knows nothing about the kernel, cards, the clock or randomness. It gets all of that from outside. So it can be tested without a virtual machine, even with lost packets.

| Module | Job |
|---|---|
| `wire` | Parses and builds packets: Ethernet, ARP, IPv4, IPv6, UDP, TCP |
| `stack` | Holds everything together and manages the sockets |
| `tcp` | Connections, retransmissions, pacing |
| `dhcp` | Gets an IPv4 address from the router |
| `manual` | Reads and writes manually entered addresses |
| `ndp` | Finds neighbors and addresses with IPv6 |
| `identity` | Chooses the MAC address per network |
| `watch` | Looks for signs of eavesdropping |
| `dns` | Looks up the address for a name |
| `sha256` | Computes the hash of programs |
| `ntp` | Queries the time |
| `firewall` | Decides per packet |
| `agent` | Compares which folders and network destinations an AI agent may use |
| `outside` | Notices from the replies whether the internet is reachable. It never sends packets of its own |
| `meter`, `history` | Count who transfers how much |

For TCP, the top of the file says which RFCs apply. RFCs are the public standards of the internet.

What does not exist yet:

- Fragmented packets are dropped.
- DHCP for IPv6 is missing. The address is derived from what the router advertises.
- With IPv6 only one router counts.

## network.rs: the link to the kernel

`os/kernel/src/network.rs` first looks for a virtio card, then for an Intel one. A dedicated thread fetches packets and passes them to `netz`. If a lot arrives, it takes short breaks so that the rest of the system keeps running.

Every socket belongs to the process that opened it. When the process ends, the kernel closes its sockets. Without a network card, programs on the same machine can still talk to each other.

## Static IPv4 address

Normally the router assigns the address. In the settings under "Netzwerk" (Network), "Adapter" (Adapter) you can also enter it yourself, for this network or for all.

`os/kernel/src/adapter.rs` first asks with a confirmation card and tries out the values. If the gateway does not answer within 15 seconds, the old ones apply again. Only then does the kernel save the address in `C:\Windows\Adressen.txt`. It recognizes a network by its router.

## Name of the PC

The name belongs to the kernel. `os/kernel/src/computer.rs` reads it from the registry at startup, under `Tcpip\Parameters`, and keeps all places there the same. Everything else asks the kernel: `hostname`, `GetComputerName` and the request to the router. Only administrators may change it, and it applies at once.

Letters without umlauts, digits and hyphens are allowed. The short name for old programs is derived from it: capital letters and at most 15 characters.

## Unrecognized in foreign networks

Every network card has a fixed address, the MAC address. It makes a PC recognizable everywhere. So in public and unknown networks NyuOS uses a random one and does not tell its name.

- A random address is valid per network and day. It never changes in the middle of a connection.
- In private networks and domains the PC shows its real address and its name.
- When you plug in a cable, the network is still unknown. NyuOS starts with a random address and switches once you choose "Privat" (Private). Next time it knows the network.
- Per network there is "Automatisch" (automatic), "Erkennbar" (recognizable) and "Unerkannt" (unrecognized). Recognizable means always the same, real address. Unrecognized means a different one every day and no name.

The rules are in `os/netz/src/identity.rs`, the kernel part in `os/kernel/src/identity.rs`. Everything is remembered in `C:\Windows\Netzadressen.txt`.

Limits: The virtio card cannot filter for another address and lets everything through meanwhile. If a network only gives addresses to known devices, you need "Erkennbar" there. Anyone who fakes your known router including its MAC address gets to see the real address.

## Is someone listening?

`os/netz/src/watch.rs` and `os/kernel/src/watch.rs` look for traces of someone getting in between:

| Sign | When it counts |
|---|---|
| Two devices answer for the router | Always |
| A known router has another MAC address | In private networks only in the event log, there it is usually a new router |
| A second server hands out addresses | If it names other routers or name servers |
| Other name servers than usual | Not for your own server in the private network |
| New proxy | From a public network or new in the registry |
| New root certificate | If it does not come with NyuOS |

Your own name server in a private network, for example with a blocklist, is never a sign. A missing report is better than many wrong ones.

Someone who only listens silently leaves no traces. If nothing stood out, it says "Niemand hört mit" (Nobody is listening in), with this note in small print below. NyuOS does not check name servers over IPv6 yet.

## AFD: waiting for many connections

Servers and browsers wait for many connections at once. On Windows this goes through the device `\Device\Afd`. Some programs talk to it directly, bypassing the usual library. So this device also exists in NyuOS, in `os/kernel/src/network/afd.rs`. It reports in the background as soon as something happens on a socket.

`os/kernel/src/network/requests.rs` handles sending and receiving in the background.

## Firewall

All packets pass through the firewall, in both directions. It sits in two places: `os/netz/src/firewall.rs` decides about packets, `os/kernel/src/firewall.rs` knows the rules and asks you. Your own rules by port and address are in `filter.rs` and `firewall/filters.rs` next to them.

| Direction | Rule |
|---|---|
| Outbound | Only once you have allowed it for the program |
| Replies from outside | Get in if the program asked before |
| New connections from outside | Closed until you explicitly allow them. And even then only from your own network |
| On the same machine | Allowed, except for programs in a sandbox |

### What a permission applies to

- It applies to a file with exactly this content. This is checked with SHA-256, a kind of fingerprint. A replaced program has to ask again.
- It applies per network type: private, domain or public. An unknown network counts as public.
- If you change the network, the other rules apply immediately, also to running programs.
- If a program has tampered with another one, both need a permission. So none can hide behind an allowed one.

### How you are asked

The kernel draws the prompt. No program can answer it itself. As long as you have not answered, the connection hangs. The settings may remove permissions. A new one is only ever granted through such a prompt card. Only parts of the system that the kernel itself starts may go out without asking, for example the clock synchronization.

If the kernel cannot read the rules, nobody may go out. So in case of doubt it is closed, not open.

### Your own rules

In the Admin Center you create rules by program, port, protocol, address and network. The decision is made in this order:

1. If a blocking rule matches, that is final.
2. If the network is set to "everything closed from outside", nothing gets in from outside, not even with a rule.
3. If you said no to the program, that stands. No rule overrides it.
4. If an allowing rule matches, it gets through.
5. Otherwise what you allowed the program applies. NyuOS asks you about new programs, or blocks them if you set that for this network.

- Stricter applies immediately. Anything that lets more through than before only applies after a yes on the kernel's prompt card.
- Only the Admin Center can change the rules (`NyuOrderFirewall`). They are in `C:\Windows\Firewall-Regeln.txt`, which no program can reach.
- A rule that allows a program applies to exactly this file. After an update you have to confirm it once.
- If the rules cannot be read, everything stays closed from outside.

## History

`history.rs` records per account which program transferred how much with whom. What was transferred is not recorded. The history stays on the machine, can be turned off and can only be seen in the settings.

## Time of day

`clock.rs` synchronizes the clock over the internet. If the server supports NTS, its replies are secured. NTS is NTP with authentication. A separate program in a sandbox fetches the key for it. It cannot set the clock itself.

Once a server has worked securely, unsigned replies may only shift the clock a little and never before the last secured time. This also applies after a reboot. Otherwise someone could block NTS and use a wrong time to make expired certificates valid again.

## If you change something here

- New protocol work belongs in `os/netz`, with a test in `os/netz/src/tests`.
- Packets from the network are hostile. Check every length before you read.
- Every queue needs an upper limit. Otherwise someone outside fills up the memory.
- In tests and examples, only use names like `example.com` and addresses from the documentation ranges, for example `192.0.2.1`.
