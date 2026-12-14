# every request: https, allowed host, public ips only. redirects get followed one hop at a time with the same checks, and we connect to the exact ip we checked (no second dns lookup)


class Hosts: # list of hostnames (subdomains count) or anywhere
    def __init__(self, *names, anywhere=False):
        self.names = tuple(name.lower() for name in names)
        self.anywhere = anywhere

    def allows(self, host):
        if self.anywhere:
            return True
        return any(host == name or host.endswith("." + name) for name in self.names)

    def __add__(self, other):
        return Hosts(*(self.names + other.names), anywhere=self.anywhere or other.anywhere)


ANYWHERE = Hosts(anywhere=True) # customer typed link, any public https host

_TLS = ssl.create_default_context()
_CONNECTIONS = threading.BoundedSemaphore(16)

CONNECT_TIMEOUT = 20
READ_TIMEOUT = 60
CHUNK = 256 * KB
SPLIT_FROM = 24 * MB # big files get pulled over several connections, some hosts cap each one at a few hundred KB/s. 100MB goes from ~10 min to ~1
SPLIT_PART = 8 * MB
SPLIT_CONNECTIONS = 8


class _TryAgain(Exception):
    """Worth another try (network trouble, busy server)."""


class _NoParts(Exception):
    """Host claimed range support and then didn't, fetch it whole."""


def check_url(url, hosts): # parsed url if allowed, else raises Unsafe
    if not isinstance(url, str) or len(url) > 4000:
        raise Unsafe("The download address is not usable.")
    try:
        parts = urllib.parse.urlsplit(url.strip())
        port = parts.port
    except ValueError:
        raise Unsafe("The download address is not usable.") from None
    host = (parts.hostname or "").lower().rstrip(".")
    if parts.scheme != "https":
        raise Unsafe("Only https download addresses are allowed.")
    if not host or parts.username or parts.password or port not in (None, 443):
        raise Unsafe("The download address is not usable.")
    try:
        ipaddress.ip_address(host)
    except ValueError:
        pass
    else:
        raise Unsafe("Download addresses must use a host name, not a number.")
    if not hosts.allows(host):
        raise Unsafe(f"Downloads from {host} are not allowed here.")
    return parts, host


_NAT64 = ipaddress.ip_network("64:ff9b::/96") # ipv6 that wraps an ipv4 really connects to the ipv4, so judge that one
_IPV4_COMPATIBLE = ipaddress.ip_network("::/96")


def _inner_address(address): # what a connection to address really hits, None if unclear. python thinks 64:ff9b::7f00:1 is public, behind a nat64 gateway it's 127.0.0.1
    if address.version == 4:
        return address
    if address.ipv4_mapped is not None:
        return address.ipv4_mapped
    if address in _NAT64:
        return ipaddress.IPv4Address(int(address) & 0xFFFFFFFF)
    if address in _IPV4_COMPATIBLE or address.sixtofour is not None or address.teredo is not None:
        return None # long dead and no download service sits behind one
    return address


def _public_addresses(host): # ipv4 first, refuses names pointing at private networks
    try:
        found = socket.getaddrinfo(host, 443, type=socket.SOCK_STREAM)
    except OSError as error:
        raise _TryAgain(f"could not find {host} ({error})") from None
    addresses = []
    for family, _type, _proto, _name, sockaddr in found:
        address = _inner_address(ipaddress.ip_address(sockaddr[0].split("%")[0]))
        if address is None or not address.is_global or address.is_multicast:
            raise Unsafe(f"{host} points at a private network address.")
        if (family, sockaddr[0]) not in addresses:
            addresses.append((family, sockaddr[0]))
    addresses.sort(key=lambda item: 0 if item[0] == socket.AF_INET else 1)
    return [address for _family, address in addresses]


class _Connection(http.client.HTTPSConnection): # https connection pinned to the addresses that passed the check
    def connect(self):
        last_error = None
        for address in _public_addresses(self.host):
            try:
                raw = socket.create_connection((address, 443), timeout=CONNECT_TIMEOUT)
                raw.settimeout(self.timeout)
                self.sock = _TLS.wrap_socket(raw, server_hostname=self.host)
                return
            except ssl.SSLCertVerificationError as error:
                raise Fail(f"{self.host} has an invalid security certificate ({error.reason}).")
            except OSError as error:
                last_error = error
        raise _TryAgain(f"could not connect to {self.host} ({last_error})")


def _request_path(parts):
    path = urllib.parse.quote(parts.path or "/", safe="/%:@!$&'()*+,;=-._~") # urls from pack lists sometimes have raw spaces or accented letters
    if parts.query:
        path += "?" + urllib.parse.quote(parts.query, safe="/%:@!$&'()*+,;=-._~?")
    return path


def open_url(url, hosts, headers=None, method="GET", body=None): # one request + its redirects, returns (response, connection, final url). caller reads the response and closes the connection
    for _hop in range(8):
        parts, host = check_url(url, hosts)
        send = {
            "User-Agent": USER_AGENT,
            "Accept": "*/*",
            "Accept-Encoding": "identity",
            "Connection": "close",
        }
        send.update(headers or {})
        connection = _Connection(host, timeout=READ_TIMEOUT)
        try:
            connection.request(method, _request_path(parts), body=body, headers=send)
            response = connection.getresponse()
        except Fail:
            connection.close()
            raise
        except (OSError, http.client.HTTPException) as error:
            connection.close()
            raise _TryAgain(f"{host} did not answer ({error})") from None
        if response.status in (301, 302, 303, 307, 308):
            location = response.getheader("Location")
            connection.close()
            if not location:
                raise _TryAgain(f"{host} sent a redirect without an address")
            url = urllib.parse.urljoin(url, location)
            if response.status == 303 or (response.status in (301, 302) and method != "GET"):
                method, body = "GET", None
            continue
        return response, connection, url
    raise Fail("The download was redirected too many times.")


def _status_problem(response, host): # http status -> the right kind of failure
    status = response.status
    if status in (408, 425, 429, 500, 502, 503, 504, 520, 521, 522, 523, 524):
        wait = 0.0
        with contextlib.suppress(TypeError, ValueError):
            wait = min(30.0, float(response.getheader("Retry-After") or 0))
        problem = _TryAgain(f"{host} answered with status {status}")
        problem.wait = wait
        return problem
    if status == 404:
        return Fail(f"The file is no longer available on {host} (not found).")
    if status in (401, 403):
        return Fail(f"{host} refused the download (status {status}).")
    return Fail(f"{host} answered with status {status}.")


def _with_retries(action, what, attempts=5): # retries retryable failures with a growing delay
    delay = 1.5
    for attempt in range(1, attempts + 1):
        try:
            return action()
        except _TryAgain as problem:
            if attempt == attempts:
                raise Fail(f"Could not download {what}: {problem}.") from None
            time.sleep(max(delay, getattr(problem, "wait", 0.0)))
            delay = min(20.0, delay * 2)


def get_bytes(url, hosts, limit=32 * MB, headers=None, method="GET", body=None, what=None): # small doc into memory
    def once():
        response, connection, final_url = open_url(url, hosts, headers, method, body)
        try:
            host = urllib.parse.urlsplit(final_url).hostname
            if response.status != 200:
                raise _status_problem(response, host)
            try:
                data = response.read(limit + 1)
            except (OSError, http.client.HTTPException) as error:
                raise _TryAgain(f"the connection to {host} broke ({error})") from None
            if len(data) > limit:
                raise Fail(f"The answer from {host} is larger than expected.")
            return data
        finally:
            connection.close()

    return _with_retries(once, what or urllib.parse.urlsplit(url).hostname or "a file")


def get_json(url, hosts, limit=32 * MB, headers=None, what=None):
    data = get_bytes(url, hosts, limit, headers, what=what)
    try:
        return json.loads(data)
    except ValueError:
        raise Fail(f"{urllib.parse.urlsplit(url).hostname} sent an answer that could not be read.") from None


def post_json(url, hosts, payload, limit=32 * MB, what=None):
    data = get_bytes(
        url,
        hosts,
        limit,
        {"Content-Type": "application/json"},
        "POST",
        json.dumps(payload).encode("utf-8"),
        what,
    )
    try:
        return json.loads(data)
    except ValueError:
        raise Fail(f"{urllib.parse.urlsplit(url).hostname} sent an answer that could not be read.") from None


def file_hashes(path, names): # hex digests for the given hash names (sha1, sha256, sha512, md5)
    digests = {name: hashlib.new(name) for name in names}
    with open(path, "rb") as handle:
        while True:
            block = handle.read(1 * MB)
            if not block:
                break
            for digest in digests.values():
                digest.update(block)
    return {name: digest.hexdigest() for name, digest in digests.items()}


_HASH_NAMES = ("sha512", "sha256", "sha1", "md5")


def _stream_to(response, handle, offset, stop, host, tick, limit): # response body into the file at offset, up to stop bytes
    position = offset
    while stop is None or position < stop:
        want = CHUNK if stop is None else min(CHUNK, stop - position)
        try:
            block = response.read(want)
        except (OSError, http.client.HTTPException) as error:
            problem = _TryAgain(f"the connection to {host} broke ({error})")
            problem.position = position
            raise problem from None
        if not block:
            break
        os.pwrite(handle.fileno(), block, position)
        position += len(block)
        if tick:
            tick(len(block))
        if limit is not None and position > limit:
            raise Fail("The file is larger than this installer accepts.")
    return position


def _fetch_part(url, hosts, handle, start, end, tick): # bytes start..end inclusive, resumes where a failure left off
    position = start
    delay = 1.5
    for attempt in range(1, 7):
        try:
            with _CONNECTIONS:
                response, connection, final_url = open_url(
                    url, hosts, {"Range": f"bytes={position}-{end}"}
                )
                try:
                    host = urllib.parse.urlsplit(final_url).hostname
                    if response.status != 206:
                        if response.status == 200:
                            raise _NoParts()
                        raise _status_problem(response, host)
                    position = _stream_to(response, handle, position, end + 1, host, tick, None)
                finally:
                    connection.close()
            if position >= end + 1:
                return
            raise _TryAgain("the download stopped early")
        except _TryAgain as problem:
            position = getattr(problem, "position", position)
            if attempt == 6:
                raise
            time.sleep(max(delay, getattr(problem, "wait", 0.0)))
            delay = min(20.0, delay * 2)


def _download_once(url, destination, hosts, limit, tick, in_parts): # one attempt at the whole file, returns bytes written
    counted = [0]

    def count(amount):
        counted[0] += amount
        if tick:
            tick(amount)

    try:
        with open(destination, "wb") as handle:
            with _CONNECTIONS:
                response, connection, final_url = open_url(url, hosts)
                try:
                    host = urllib.parse.urlsplit(final_url).hostname
                    if response.status != 200:
                        raise _status_problem(response, host)
                    length = response.getheader("Content-Length")
                    length = int(length) if length and length.isdigit() else None
                    if length is not None and length > limit:
                        raise Fail(
                            f"The file is {human_size(length)}, more than this installer accepts."
                        )
                    ranges = (response.getheader("Accept-Ranges") or "").lower() == "bytes"
                    split = in_parts and ranges and length is not None and length >= SPLIT_FROM
                    first_stop = SPLIT_PART if split else None
                    written = _stream_to(response, handle, 0, first_stop, host, count, limit)
                finally:
                    connection.close()

            if not split:
                if length is not None and written != length:
                    raise _TryAgain("the download stopped early")
                return written

            handle.truncate(length) # rest of a big file, a few parts at a time
            parts = []
            start = written
            size = max(SPLIT_PART, -(-(length - written) // SPLIT_CONNECTIONS))
            while start < length:
                parts.append((start, min(length, start + size) - 1))
                start += size
            with concurrent.futures.ThreadPoolExecutor(len(parts)) as pool:
                jobs = [
                    pool.submit(_fetch_part, final_url, hosts, handle, first, last, count)
                    for first, last in parts
                ]
                for job in jobs:
                    job.result()
            return length
    except BaseException:
        if tick and counted[0]: # give the progress bar back what this attempt counted
            tick(-counted[0])
        raise


def download(url, destination, hosts, size=None, hashes=None, limit=8 * GB, tick=None, what=None): # downloads + verifies. hashes = {"sha1": ..., "sha512": ...}, the strongest one given gets checked. tick(n) gets bytes as they arrive (negative when an attempt gets thrown away)
    what = what or destination.name
    destination.parent.mkdir(parents=True, exist_ok=True)
    wanted = None
    for name in _HASH_NAMES:
        value = (hashes or {}).get(name)
        if isinstance(value, str) and value.strip():
            wanted = (name, value.strip().lower())
            break

    in_parts = [True]

    def once():
        try:
            written = _download_once(url, destination, hosts, limit, tick, in_parts[0])
        except _NoParts:
            in_parts[0] = False
            raise _TryAgain("the host does not serve this file in parts") from None
        problem = None
        if size is not None and size > 0 and written != size:
            problem = f"it is {written:,} bytes instead of {size:,}"
        elif wanted:
            actual = file_hashes(destination, [wanted[0]])[wanted[0]]
            if actual != wanted[1]:
                problem = "it does not match its checksum"
        if problem:
            if tick:
                tick(-written)
            raise _TryAgain(problem)
        return written

    try:
        return _with_retries(once, what)
    except Fail:
        with contextlib.suppress(OSError):
            destination.unlink()
        raise


class Fetch: # one file for download_all()
    def __init__(self, url, destination, hosts, size=None, hashes=None, name=None, required=True, mirrors=()):
        self.url = url
        self.destination = destination
        self.hosts = hosts
        self.size = size
        self.hashes = hashes or {}
        self.name = name or destination.name
        self.required = required
        self.mirrors = tuple(mirrors)
        self.error = None


def download_all(fetches, label, limit_each=4 * GB, workers=8): # returns the failed non-required fetches. raises Fail if a required one can't be downloaded, after the rest finish
    if not fetches:
        return []
    known = all(fetch.size for fetch in fetches)
    total_bytes = sum(fetch.size or 0 for fetch in fetches)
    lock = threading.Lock()
    state = {"bytes": 0, "files": 0}

    def show():
        if known and total_bytes:
            fraction = state["bytes"] / total_bytes
            text = (
                f"{label}: {state['files']:,} of {len(fetches):,} "
                f"({human_size(state['bytes'])} of {human_size(total_bytes)})"
            )
        else:
            fraction = state["files"] / len(fetches)
            text = f"{label}: {state['files']:,} of {len(fetches):,}"
        PROGRESS.update(fraction, text)

    def tick(amount):
        with lock:
            state["bytes"] += amount
        show()

    def run(fetch):
        last = None
        for url in (fetch.url,) + fetch.mirrors:
            try:
                download(url, fetch.destination, fetch.hosts, fetch.size, fetch.hashes, limit_each, tick, fetch.name)
                last = None
                break
            except Fail as failure:
                last = failure
        fetch.error = last
        with lock:
            state["files"] += 1
        show()
        return fetch

    with concurrent.futures.ThreadPoolExecutor(max(1, min(workers, len(fetches)))) as pool:
        finished = list(pool.map(run, fetches))

    failed = [fetch for fetch in finished if fetch.error is not None]
    blocking = [fetch for fetch in failed if fetch.required]
    if blocking:
        for fetch in blocking[:8]:
            note(f"{fetch.name}: {fetch.error}")
        if len(blocking) == 1:
            raise Fail(str(blocking[0].error))
        raise Fail(f"{len(blocking)} files could not be downloaded. The first: {blocking[0].error}")
    return failed
