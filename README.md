<p align="center"><img src="icon/SpeedTest-256.png" width="128" alt="Speed Test's icon: a speedometer"></p>

# Speed Test

How fast your 3DS's Wi-Fi really is, measured on the console: ping and
jitter, download and upload, against Cloudflare's speed test servers. An
[AuroraOS](https://github.com/TeamAuroraOS/AuroraOS) app, written in Rust with
[aurora-rs](https://github.com/Belligerently/aurora-rs).

## What it measures

- **Download**: the bytes the app reads off its own TCP connection, over
  10 seconds, leaving out the first while TCP speeds up. The peak is the
  fastest half second. This is what the 3DS receives, its network stack's
  32 KB receive window included, not what the access point could send.
- **Upload**: the bytes the console takes from the app to send, over
  10 seconds in the same way.
- **Ping and jitter**: the median of ten HTTP round trips on an open
  connection, and the average change between one and the next.

It talks to `speed.cloudflare.com` over plain HTTP, so encryption costs no
speed, and shows the Cloudflare location that answered. Nothing else is sent:
no account, no IDs, no results. The last 100 results stay on the console, in
`sdmc:/Aurora/Apps/C/SpeedTest/history.txt`.

The 3DS only has 802.11b/g Wi-Fi, so expect a few Mbps where a phone on the
same network gets far more.

## Using it

Copy `SpeedTest.bin` to `sdmc:/Aurora/Apps/C/` and start it from the Home
Menu (it needs the GPU and the network, which an app started there has).

| | |
|--|--|
| A, or touch Start | run a test |
| B | stop a test |
| START | quit |

## Building

Needs Rust with `rustup target add armv5te-unknown-linux-gnueabi`,
devkitARM, and an AuroraOS checkout:

```sh
AURORA=~/AuroraOS ./build.sh
```

That makes `build/SpeedTest.bin` with both icons: the 1-bit `SpeedTest.icon`
and the colour one `tools/mkicon.py` draws and embeds (`python3
tools/mkicon.py png out.png 256` for a big one).

## License

GPL-3.0, like AuroraOS.

<p align="center">Built with Aurora RS</p>
<p align="center"><a href="https://github.com/Belligerently/aurora-rs"><img src="https://raw.githubusercontent.com/Belligerently/aurora-rs/main/assets/logo.png" width="320" alt="Aurora RS"></a></p>
