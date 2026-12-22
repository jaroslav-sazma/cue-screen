import Darwin
import Foundation
import Network
import Observation
import dnssd

nonisolated enum LocalNetwork {
    static let serviceType = "_rfb._tcp"

    // A magic packet to the broadcast address of each interface of this Mac on `network`, bound
    // to that interface. Returns how many went.
    @discardableResult
    static func sendWakeOnLAN(to address: MACAddress, on network: IPv4Network) -> Int {
        let packet = WakeOnLAN.packet(for: address)
        var sent = 0
        for interface in WakeOnLAN.interfaces(on: network, among: interfaces()) {
            guard let broadcast = interface.broadcast else { continue }
            let socket = Darwin.socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP)
            guard socket >= 0 else {
                Log.wake.error("No socket for Wake-on-LAN: \(errno)")
                continue
            }
            defer { close(socket) }
            var on: Int32 = 1
            var index = UInt32(interface.index)
            let size = socklen_t(MemoryLayout<Int32>.size)
            guard setsockopt(socket, SOL_SOCKET, SO_BROADCAST, &on, size) == 0,
                setsockopt(socket, IPPROTO_IP, IP_BOUND_IF, &index, size) == 0
            else { continue }
            setsockopt(socket, SOL_SOCKET, SO_NOSIGPIPE, &on, size)
            var target = sockaddr_in()
            target.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
            target.sin_family = sa_family_t(AF_INET)
            target.sin_port = WakeOnLAN.port.bigEndian
            withUnsafeMutableBytes(of: &target.sin_addr) { $0.copyBytes(from: broadcast) }
            let result = withUnsafePointer(to: &target) { pointer in
                pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { address in
                    packet.withUnsafeBytes { bytes in
                        sendto(
                            socket, bytes.baseAddress, bytes.count, 0, address,
                            socklen_t(MemoryLayout<sockaddr_in>.size))
                    }
                }
            }
            if result == packet.count {
                sent += 1
            }
        }
        Log.wake.info("Sent Wake-on-LAN on \(sent) interfaces.")
        return sent
    }

    static func canWake(on network: IPv4Network) -> Bool {
        !WakeOnLAN.interfaces(on: network, among: interfaces()).isEmpty
    }

    // This Mac's IPv4 addresses, on interfaces that are up and not the loopback.
    static func interfaces() -> [LocalInterface] {
        var list: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&list) == 0, let first = list else { return [] }
        defer { freeifaddrs(list) }
        var interfaces: [LocalInterface] = []
        for entry in sequence(first: first, next: { $0.pointee.ifa_next }) {
            let flags = Int32(entry.pointee.ifa_flags)
            guard flags & IFF_UP != 0, flags & IFF_LOOPBACK == 0,
                let address = ipv4(entry.pointee.ifa_addr),
                let netmask = ipv4(entry.pointee.ifa_netmask),
                let network = IPv4Network(address: address, netmask: netmask)
            else { continue }
            let index = Int(if_nametoindex(entry.pointee.ifa_name))
            guard index > 0 else { continue }
            let broadcast =
                flags & IFF_BROADCAST != 0 ? ipv4(entry.pointee.ifa_dstaddr) : nil
            interfaces.append(
                LocalInterface(
                    index: index, address: address, network: network, broadcast: broadcast))
        }
        return interfaces
    }

    private static func ipv4(_ address: UnsafeMutablePointer<sockaddr>?) -> [UInt8]? {
        guard let address, address.pointee.sa_family == AF_INET else { return nil }
        return address.withMemoryRebound(to: sockaddr_in.self, capacity: 1) {
            var value = $0.pointee.sin_addr
            return withUnsafeBytes(of: &value) { Array($0) }
        }
    }

    // The hardware address of the Mac a session just reached and the IPv4 network it is on, if
    // it is on this Mac's link: the neighbour table holds an entry for it then.
    static func hardwareAddress(host: String, port: UInt16) -> (MACAddress, IPv4Network)? {
        let addresses = resolve(host: host, port: port)
        guard !addresses.isEmpty else { return nil }
        let entries =
            NeighborTable.parse(neighborDump(family: AF_INET))
            + NeighborTable.parse(neighborDump(family: AF_INET6))
        guard let entry = NeighborTable.entry(of: addresses, in: entries),
            let network = WakeOnLAN.network(
                of: entry, macAddresses: addresses, among: interfaces())
        else { return nil }
        return (entry.hardware, network)
    }

    private static func resolve(host: String, port: UInt16) -> [[UInt8]] {
        var hints = addrinfo()
        hints.ai_family = AF_UNSPEC
        hints.ai_socktype = SOCK_STREAM
        var list: UnsafeMutablePointer<addrinfo>?
        guard getaddrinfo(host, String(port), &hints, &list) == 0, let first = list else {
            return []
        }
        defer { freeaddrinfo(list) }
        var addresses: [[UInt8]] = []
        for entry in sequence(first: first, next: { $0.pointee.ai_next }) {
            guard let address = entry.pointee.ai_addr else { continue }
            switch Int32(address.pointee.sa_family) {
            case AF_INET:
                address.withMemoryRebound(to: sockaddr_in.self, capacity: 1) {
                    var value = $0.pointee.sin_addr
                    addresses.append(withUnsafeBytes(of: &value) { Array($0) })
                }
            case AF_INET6:
                address.withMemoryRebound(to: sockaddr_in6.self, capacity: 1) {
                    var value = $0.pointee.sin6_addr
                    addresses.append(withUnsafeBytes(of: &value) { Array($0) })
                }
            default:
                break
            }
        }
        return addresses
    }

    private static func neighborDump(family: Int32) -> [UInt8] {
        var mib: [Int32] = [CTL_NET, PF_ROUTE, 0, family, NET_RT_FLAGS, RTF_LLINFO]
        // The table may grow between asking for its size and reading it.
        for _ in 0..<3 {
            var size = 0
            guard sysctl(&mib, UInt32(mib.count), nil, &size, nil, 0) == 0 else { return [] }
            guard size > 0 else { return [] }
            size += size / 4
            var buffer = [UInt8](repeating: 0, count: size)
            if sysctl(&mib, UInt32(mib.count), &buffer, &size, nil, 0) == 0 {
                return Array(buffer.prefix(size))
            }
            guard errno == ENOMEM else { return [] }
        }
        return []
    }
}

// A Bonjour service resolved through mDNSResponder, on any interface or on `interface`. With
// `wakes`, a Mac that sleeps behind a Bonjour Sleep Proxy is woken by the proxy, which needs an
// interface: mDNSResponder refuses it on any (kDNSServiceErr_BadParam). The answer comes on the
// main queue, nil after `timeout` without one; nothing comes after cancel.
final class BonjourResolver {
    struct Service: Equatable {
        let host: String
        let port: UInt16
        let interface: UInt32
    }

    private var reference: DNSServiceRef?
    private var cancelled = false
    private let completion: (Service?) -> Void
    private var context: Unmanaged<Box>?
    private var deadline: DispatchWorkItem?

    private final class Box {
        weak var resolver: BonjourResolver?
    }

    init(
        name: String, interface: UInt32 = 0, wakes: Bool = false, timeout: TimeInterval? = nil,
        completion: @escaping (Service?) -> Void
    ) {
        self.completion = completion
        let box = Box()
        box.resolver = self
        let context = Unmanaged.passRetained(box)
        self.context = context
        var reference: DNSServiceRef?
        let flags: DNSServiceFlags = wakes ? DNSServiceFlags(kDNSServiceFlagsWakeOnResolve) : 0
        let status = DNSServiceResolve(
            &reference, flags, interface, name, LocalNetwork.serviceType, "local.",
            { _, _, interface, error, _, host, port, _, _, context in
                guard let context else { return }
                let box = Unmanaged<Box>.fromOpaque(context).takeUnretainedValue()
                let service =
                    error == kDNSServiceErr_NoError
                    ? host.map {
                        Service(
                            host: String(cString: $0).trimmingSuffix("."),
                            port: UInt16(bigEndian: port), interface: interface)
                    } : nil
                MainActor.assumeIsolated { box.resolver?.finish(service) }
            }, context.toOpaque())
        guard status == kDNSServiceErr_NoError, let reference else {
            Log.wake.error("Bonjour could not resolve the Mac: \(status)")
            context.release()
            self.context = nil
            failLater()
            return
        }
        guard DNSServiceSetDispatchQueue(reference, .main) == kDNSServiceErr_NoError else {
            Log.wake.error("Bonjour could not be scheduled.")
            DNSServiceRefDeallocate(reference)
            context.release()
            self.context = nil
            failLater()
            return
        }
        self.reference = reference
        if let timeout {
            let deadline = DispatchWorkItem { [weak self] in self?.finish(nil) }
            self.deadline = deadline
            DispatchQueue.main.asyncAfter(deadline: .now() + timeout, execute: deadline)
        }
    }

    // Not from inside init, and not once cancelled.
    private func failLater() {
        DispatchQueue.main.async { [weak self] in
            guard let self, !self.cancelled else { return }
            self.cancelled = true
            self.completion(nil)
        }
    }

    private func finish(_ service: Service?) {
        guard reference != nil else { return }
        cancel()
        completion(service)
    }

    func cancel() {
        cancelled = true
        deadline?.cancel()
        deadline = nil
        if let reference {
            DNSServiceRefDeallocate(reference)
        }
        reference = nil
        context?.release()
        context = nil
    }

    isolated deinit {
        cancel()
    }
}

extension String {
    nonisolated func trimmingSuffix(_ suffix: String) -> String {
        hasSuffix(suffix) ? String(dropLast(suffix.count)) : self
    }
}

// The Macs that offer Screen Sharing on the local network, while something wants to know.
@Observable
final class NearbyMacs {
    private(set) var names: [String] = []
    @ObservationIgnored private var browser: NWBrowser?

    func start() {
        guard browser == nil else { return }
        let browser = NWBrowser(
            for: .bonjour(type: LocalNetwork.serviceType, domain: "local."), using: .tcp)
        browser.browseResultsChangedHandler = { [weak self] results, _ in
            let names = results.compactMap { result -> String? in
                if case .service(let name, _, _, _) = result.endpoint { return name }
                return nil
            }
            MainActor.assumeIsolated {
                self?.names = Array(Set(names)).sorted {
                    $0.localizedStandardCompare($1) == .orderedAscending
                }
            }
        }
        browser.stateUpdateHandler = { state in
            if case .failed(let error) = state {
                Log.wake.error("Browsing for Macs failed: \(error, privacy: .public)")
            }
        }
        browser.start(queue: .main)
        self.browser = browser
    }

    func stop() {
        browser?.cancel()
        browser = nil
        names = []
    }
}
