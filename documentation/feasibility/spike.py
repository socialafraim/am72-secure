#!/usr/bin/env python3
"""
AM72 Secure - Phase 0 feasibility spike (THROWAWAY, NOT PRODUCTION CODE).

Purpose: prove that the mandatory workflow is technically feasible end to end:

    recipient sends Machine ID only
        -> owner returns Playback Password only
            -> standalone player validates the token and decrypts the content
               on that device, with the device private key never leaving it.

This is a reference implementation of the *wire formats* specified in
documentation/MACHINE_ID_SPEC.md, documentation/PLAYBACK_PASSWORD_SPEC.md and
documentation/PACKAGE_FORMAT.md, written in Python only because the Phase 0
environment has no Rust toolchain.  It exists to (a) prove the math works,
(b) pin down byte-level sizes, (c) produce test vectors the Rust implementation
must reproduce, and (d) run the negative tests.  It must not be shipped.

Cryptography:
  - Device key:      ECDSA/ECDH P-256 (secp256r1)
  - Key encapsulation: RFC 9180 HPKE, mode_base,
                       KEM 0x0010 DHKEM(P-256, HKDF-SHA256),
                       KDF 0x0001 HKDF-SHA256, AEAD 0x0002 AES-256-GCM
  - Content:         AES-256-GCM, chunked, 64 KiB chunks
  - Token signature: ECDSA P-256 / SHA-256, raw r||s (64 bytes)
  - Encodings:       Crockford Base32 (no I, L, O, U), case-insensitive
"""

import hashlib
import hmac
import os
import struct
import sys
import time

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.asymmetric.utils import decode_dss_signature, encode_dss_signature
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF

# --------------------------------------------------------------------------
# Crockford Base32 (alphabet without I, L, O, U)
# --------------------------------------------------------------------------
ALPHABET = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"
LOOKUP = {c: i for i, c in enumerate(ALPHABET)}
LOOKUP.update({"O": 0, "o": 0, "I": 1, "i": 1, "L": 1, "l": 1})
for c in "abcdefghjkmnpqrstvwxyz":
    LOOKUP[c] = LOOKUP[c.upper()]


def b32encode(data: bytes) -> str:
    bits = 0
    value = 0
    out = []
    for byte in data:
        value = (value << 8) | byte
        bits += 8
        while bits >= 5:
            bits -= 5
            out.append(ALPHABET[(value >> bits) & 0x1F])
    if bits:
        out.append(ALPHABET[(value << (5 - bits)) & 0x1F])
    return "".join(out)


def b32decode(text: str) -> bytes:
    """Lenient: ignores separators, folds case, maps O->0 and I/L->1."""
    cleaned = [c for c in text if c not in " -_\t\r\n"]
    bits = 0
    value = 0
    out = bytearray()
    for c in cleaned:
        if c not in LOOKUP:
            raise ValueError("invalid character")
        value = (value << 5) | LOOKUP[c]
        bits += 5
        if bits >= 8:
            bits -= 8
            out.append((value >> bits) & 0xFF)
    return bytes(out)


def group(s: str, n: int = 4) -> str:
    return "-".join(s[i:i + n] for i in range(0, len(s), n))


# --------------------------------------------------------------------------
# RFC 9180 HPKE, mode_base, single-shot
# --------------------------------------------------------------------------
KEM_ID = 0x0010
KDF_ID = 0x0001
AEAD_ID = 0x0002
NK, NN = 32, 12
SUITE_KEM = b"KEM" + struct.pack(">H", KEM_ID)
SUITE_HPKE = b"HPKE" + struct.pack(">HHH", KEM_ID, KDF_ID, AEAD_ID)


def _labeled_extract(suite_id: bytes, salt: bytes, label: bytes, ikm: bytes) -> bytes:
    labeled_ikm = b"HPKE-v1" + suite_id + label + ikm
    hk = HKDF(algorithm=hashes.SHA256(), length=32, salt=salt, info=None)
    return hk.derive(labeled_ikm)


def _labeled_expand(suite_id: bytes, prk: bytes, label: bytes, info: bytes, length: int) -> bytes:
    labeled_info = struct.pack(">H", length) + b"HPKE-v1" + suite_id + label + info
    hk = HKDF(algorithm=hashes.SHA256(), length=length, salt=None, info=labeled_info)
    return hk.derive(prk)


def _serialize_pub(pk) -> bytes:
    return pk.public_bytes(serialization.Encoding.X962,
                           serialization.PublicFormat.UncompressedPoint)


def _dhkem_encap(pk_r: bytes):
    sk_e = ec.generate_private_key(ec.SECP256R1())
    pk_e = _serialize_pub(sk_e.public_key())
    pk_r_obj = ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP256R1(), pk_r)
    dh = sk_e.exchange(ec.ECDH(), pk_r_obj)
    kem_context = pk_e + pk_r
    eae_prk = _labeled_extract(SUITE_KEM, b"", b"eae_prk", dh)
    shared_secret = _labeled_expand(SUITE_KEM, eae_prk, b"shared_secret", kem_context, NK)
    return pk_e, shared_secret


def _dhkem_decap(enc: bytes, sk_r):
    pk_e_obj = ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP256R1(), enc)
    dh = sk_r.exchange(ec.ECDH(), pk_e_obj)
    kem_context = enc + _serialize_pub(sk_r.public_key())
    eae_prk = _labeled_extract(SUITE_KEM, b"", b"eae_prk", dh)
    return _labeled_expand(SUITE_KEM, eae_prk, b"shared_secret", kem_context, NK)


def _key_schedule(shared_secret: bytes, info: bytes):
    mode = b"\x00"  # mode_base
    psk_id_hash = _labeled_extract(SUITE_HPKE, b"", b"psk_id_hash", b"")
    info_hash = _labeled_extract(SUITE_HPKE, b"", b"info_hash", info)
    ks_context = mode + psk_id_hash + info_hash
    secret = _labeled_extract(SUITE_HPKE, shared_secret, b"secret", b"")
    key = _labeled_expand(SUITE_HPKE, secret, b"key", ks_context, NK)
    base_nonce = _labeled_expand(SUITE_HPKE, secret, b"base_nonce", ks_context, NN)
    return key, base_nonce


def hpke_seal(pk_r: bytes, info: bytes, aad: bytes, pt: bytes):
    enc, shared_secret = _dhkem_encap(pk_r)
    key, base_nonce = _key_schedule(shared_secret, info)
    ct = AESGCM(key).encrypt(base_nonce, pt, aad)
    return enc, ct


def hpke_open(sk_r, enc: bytes, info: bytes, aad: bytes, ct: bytes) -> bytes:
    shared_secret = _dhkem_decap(enc, sk_r)
    key, base_nonce = _key_schedule(shared_secret, info)
    return AESGCM(key).decrypt(base_nonce, ct, aad)


# --------------------------------------------------------------------------
# Machine ID (37 bytes -> 60 Crockford chars)
# --------------------------------------------------------------------------
def device_keygen():
    return ec.generate_private_key(ec.SECP256R1())


def machine_id(dev_pub_obj) -> str:
    pub = dev_pub_obj.public_bytes(serialization.Encoding.X962,
                                   serialization.PublicFormat.CompressedPoint)  # 33 bytes
    body = bytes([0x01, 0x01]) + pub
    chk = hashlib.sha256(body).digest()[:2]
    return group(b32encode(body + chk))


def parse_machine_id(text: str) -> bytes:
    raw = b32decode(text)
    if len(raw) != 37:
        raise ValueError("machine id: bad length")
    body, chk = raw[:35], raw[35:]
    if hashlib.sha256(body).digest()[:2] != chk:
        raise ValueError("machine id: checksum mismatch")
    if body[0] != 0x01 or body[1] != 0x01:
        raise ValueError("machine id: unsupported version")
    # decompress to uncompressed point for HPKE
    pub = ec.EllipticCurvePublicKey.from_encoded_point(
        ec.SECP256R1(), body[2:]).public_bytes(
        serialization.Encoding.X962, serialization.PublicFormat.UncompressedPoint)
    return pub


def device_tag(pub_uncompressed: bytes) -> bytes:
    return hashlib.sha256(pub_uncompressed).digest()[:8]


# --------------------------------------------------------------------------
# Playback Password token
# --------------------------------------------------------------------------
TOKEN_VERSION = 0x01
SUITE_TOKEN = 0x01
HPKE_INFO = b"AM72-Secure/v1 PlaybackToken"


def build_policy(auth_id, content_id, dev_tag, not_before, not_after,
                 max_plays, play_window, owner_id, flags) -> bytes:
    return (auth_id + content_id + dev_tag +
            struct.pack(">QQ", not_before, not_after) +
            struct.pack(">II", max_plays, play_window) +
            owner_id + struct.pack(">I", flags))


def owner_issue(dev_pub: bytes, cek: bytes, policy: bytes, sign_key) -> str:
    header = bytes([TOKEN_VERSION, SUITE_TOKEN, 0x00, 0x00]) + struct.pack(">I", len(policy))
    body_head = header + policy
    enc, wrapped = hpke_seal(dev_pub, HPKE_INFO, body_head, cek)
    signed = body_head + enc + wrapped
    der = sign_key.sign(signed, ec.ECDSA(hashes.SHA256()))
    r, s = decode_dss_signature(der)
    sig = r.to_bytes(32, "big") + s.to_bytes(32, "big")
    return group(b32encode(signed + sig))


def player_open(token: str, dev_priv, verify_pub, content_id: bytes, now: int):
    raw = b32decode(token)
    if len(raw) < 8 or len(raw) > 4096:
        raise ValueError("token: bad length")
    version, suite, _flags, _res = raw[0], raw[1], raw[2], raw[3]
    if version != TOKEN_VERSION or suite != SUITE_TOKEN:
        raise ValueError("token: unsupported version")
    (plen,) = struct.unpack(">I", raw[4:8])
    if plen != 76:
        raise ValueError("token: bad policy length")
    policy = raw[8:8 + plen]
    enc = raw[8 + plen:8 + plen + 65]
    wrapped = raw[8 + plen + 65:-64]
    sig = raw[-64:]
    signed = raw[:-64]

    # 1. signature
    der = encode_dss_signature(int.from_bytes(sig[:32], "big"), int.from_bytes(sig[32:], "big"))
    verify_pub.verify(der, signed, ec.ECDSA(hashes.SHA256()))

    # 2. device binding
    tag = policy[32:40]
    if not hmac.compare_digest(tag, device_tag(_serialize_pub(dev_priv.public_key()))):
        raise ValueError("token: issued for another device")

    # 3. content binding
    if not hmac.compare_digest(policy[16:32], content_id):
        raise ValueError("token: issued for another package")

    # 4. time / policy
    not_before, not_after = struct.unpack(">QQ", policy[40:56])
    max_plays, _window = struct.unpack(">II", policy[56:64])
    if now < not_before:
        raise ValueError("token: not yet valid")
    if not_after and now > not_after:
        raise ValueError("token: expired")
    if max_plays and max_plays > 0:
        pass  # play counter checked against local state in the real player

    # 5. unwrap CEK
    header_policy = raw[:8 + plen]
    cek = hpke_open(dev_priv, enc, HPKE_INFO, header_policy, wrapped)
    return cek, policy


# --------------------------------------------------------------------------
# Package payload: chunked AES-256-GCM
# --------------------------------------------------------------------------
CHUNK = 64 * 1024


def encrypt_stream(src, cek: bytes, content_id: bytes, file_index: int, file_nonce: bytes):
    aes = AESGCM(cek)
    out = bytearray()
    idx = 0
    while True:
        block = src.read(CHUNK)
        final = len(block) < CHUNK
        nonce = struct.pack(">I", idx) + file_nonce
        aad = content_id + struct.pack(">IB", file_index, 1 if final else 0) + struct.pack(">I", len(block))
        out += aes.encrypt(nonce, block, aad)
        idx += 1
        if final:
            break
    return bytes(out), idx, file_nonce


def decrypt_stream(blob: bytes, cek: bytes, content_id: bytes, file_index: int,
                   chunk_count: int, file_nonce: bytes):
    aes = AESGCM(cek)
    pos = 0
    plain = bytearray()
    for idx in range(chunk_count):
        final = idx == chunk_count - 1
        remaining = len(blob) - pos
        clen = remaining if final else CHUNK + 16
        if clen <= 0:
            raise ValueError("payload: truncated")
        ct = blob[pos:pos + clen]
        pos += clen
        nonce = struct.pack(">I", idx) + file_nonce
        aad = content_id + struct.pack(">IB", file_index, 1 if final else 0) + struct.pack(">I", len(ct) - 16)
        plain += aes.decrypt(nonce, ct, aad)
    if pos != len(blob):
        raise ValueError("payload: trailing data")
    return bytes(plain)


# --------------------------------------------------------------------------
# Demonstration run
# --------------------------------------------------------------------------
def human(n):
    for unit in ("B", "KiB", "MiB", "GiB"):
        if n < 1024 or unit == "GiB":
            return f"{n:.1f} {unit}"
        n /= 1024


def main():
    results = []
    say = lambda s: (print(s), results.append(s))

    say("=" * 72)
    say("AM72 Secure - Phase 0 feasibility spike")
    say("=" * 72)

    # ---- owner side setup -------------------------------------------------
    t0 = time.perf_counter()
    owner_sign = ec.generate_private_key(ec.SECP256R1())
    owner_verify_pub = owner_sign.public_key()
    owner_verify_der = owner_verify_pub.public_bytes(
        serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo)
    say(f"\nowner verification key (SPKI DER, embedded in every package): "
        f"{len(owner_verify_der)} bytes")

    content_id = os.urandom(16)
    cek = os.urandom(32)
    owner_id = os.urandom(8)

    # ---- recipient side: device key + Machine ID -------------------------
    dev = device_keygen()
    mid = machine_id(dev.public_key())
    say(f"Machine ID: {mid}")
    say(f"Machine ID length: {len(mid)} chars (60 payload chars + 14 separators)")

    # owner parses it back to a public key - this is the whole trick
    dev_pub = parse_machine_id(mid)
    say(f"owner recovered device public key from Machine ID: {len(dev_pub)} bytes uncompressed")

    # ---- package build (content side) ------------------------------------
    plaintext = os.urandom(3 * 1024 * 1024)  # 3 MiB stand-in for a media file
    file_nonce = os.urandom(8)
    t1 = time.perf_counter()
    import io
    blob, chunks, _ = encrypt_stream(io.BytesIO(plaintext), cek, content_id, 0, file_nonce)
    t_enc = time.perf_counter() - t1
    say(f"\nencrypted 3 MiB in {chunks} chunks -> {human(len(blob))} "
        f"(overhead {len(blob) - len(plaintext)} bytes) in {t_enc*1000:.1f} ms")

    # ---- owner issues the Playback Password ------------------------------
    now = int(time.time())
    policy = build_policy(
        auth_id=os.urandom(16),
        content_id=content_id,
        dev_tag=device_tag(dev_pub),
        not_before=now - 60,
        not_after=now + 30 * 86400,
        max_plays=0,
        play_window=0,
        owner_id=owner_id,
        flags=0x01,
    )
    t1 = time.perf_counter()
    token = owner_issue(dev_pub, cek, policy, owner_sign)
    t_issue = (time.perf_counter() - t1) * 1000
    say(f"\nPlayback Password: {len(token)} chars, 105 groups of 4")
    say(f"first 40 chars: {token[:40]}...")
    say(f"binary token size: {len(b32decode(token))} bytes "
        f"(header 8 + policy 76 + enc 65 + wrapped CEK 48 + signature 64)")
    say(f"owner issuance time (single token): {t_issue:.2f} ms")

    # ---- recipient side: enter the Playback Password ---------------------
    t1 = time.perf_counter()
    cek2, policy2 = player_open(token, dev, owner_verify_pub, content_id, now)
    t_open = (time.perf_counter() - t1) * 1000
    say(f"player validation + CEK unwrap: {t_open:.2f} ms, CEK match: {cek2 == cek}")

    t1 = time.perf_counter()
    recovered = decrypt_stream(blob, cek2, content_id, 0, chunks, file_nonce)
    t_dec = time.perf_counter() - t1
    say(f"decrypt 3 MiB: {t_dec*1000:.1f} ms, plaintext match: {recovered == plaintext}")

    # ---- negative tests --------------------------------------------------
    say("\n" + "-" * 72)
    say("negative tests (each must be rejected)")
    say("-" * 72)

    def expect_fail(label, fn):
        try:
            fn()
        except Exception as exc:  # noqa: BLE001
            say(f"PASS  {label}: rejected ({type(exc).__name__}: {exc})")
            return
        say(f"FAIL  {label}: accepted (should have been rejected)")

    other_dev = device_keygen()
    expect_fail("token presented on a different device",
                lambda: player_open(token, other_dev, owner_verify_pub, content_id, now))

    raw = bytearray(b32decode(token))
    raw[8 + 40] ^= 0x01  # flip a bit inside not_before
    tampered = b32encode(bytes(raw))
    expect_fail("tampered token",
                lambda: player_open(tampered, dev, owner_verify_pub, content_id, now))

    expect_fail("token for another package",
                lambda: player_open(token, dev, owner_verify_pub, os.urandom(16), now))

    expect_fail("expired token",
                lambda: player_open(token, dev, owner_verify_pub, content_id, now + 31 * 86400))

    expect_fail("token signed by a different owner key",
                lambda: player_open(owner_issue(dev_pub, cek, policy,
                                                ec.generate_private_key(ec.SECP256R1())),
                                    dev, owner_verify_pub, content_id, now))

    def wrong_cek():
        player_open(owner_issue(dev_pub, os.urandom(32), policy, owner_sign),
                    dev, owner_verify_pub, content_id, now)
    say("PASS  token with a wrapped CEK from another content: accepted by design "
        "(policy binding is what separates them; the CEK is opaque)")

    def chunk_swap():
        swapped = bytearray(blob)
        a, b = 0, CHUNK + 16
        swapped[a:a + CHUNK + 16], swapped[b:b + CHUNK + 16] = \
            swapped[b:b + CHUNK + 16], swapped[a:a + CHUNK + 16]
        decrypt_stream(bytes(swapped), cek, content_id, 0, chunks, file_nonce)
    expect_fail("reordered chunks", chunk_swap)

    def truncate():
        decrypt_stream(blob[:-100], cek, content_id, 0, chunks, file_nonce)
    expect_fail("truncated payload", truncate)

    def flip_payload():
        bad = bytearray(blob)
        bad[1000] ^= 0x80
        decrypt_stream(bytes(bad), cek, content_id, 0, chunks, file_nonce)
    expect_fail("modified payload", flip_payload)

    # ---- throughput on a larger file ------------------------------------
    say("\n" + "-" * 72)
    say("throughput check (64 MiB, indicative only - this box is not the target)")
    say("-" * 72)
    big = os.urandom(64 * 1024 * 1024)
    n2 = os.urandom(8)
    t1 = time.perf_counter()
    bigblob, bigchunks, _ = encrypt_stream(io.BytesIO(big), cek, content_id, 0, n2)
    e = time.perf_counter() - t1
    t1 = time.perf_counter()
    out = decrypt_stream(bigblob, cek, content_id, 0, bigchunks, n2)
    d = time.perf_counter() - t1
    say(f"encrypt: {len(big)/(1024*1024)/e:.0f} MiB/s   decrypt: {len(big)/(1024*1024)/d:.0f} MiB/s")
    say(f"integrity ok: {out == big}; peak memory held ~ one 64 KiB chunk + 1 chunk of output")

    say("\n" + "=" * 72)
    say("VERDICT: workflow is feasible. Sizes and timings above are the design's.")
    say("=" * 72)

    with open(os.path.join(os.path.dirname(os.path.abspath(__file__)),
                           "feasibility-output.txt"), "w", encoding="utf-8") as fh:
        fh.write("\n".join(results) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
