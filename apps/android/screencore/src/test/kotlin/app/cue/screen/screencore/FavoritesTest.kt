package app.cue.screen.screencore

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class FavoritesTest {

    @Test
    fun `a Mac is added with its first account, and only up to the limit`() {
        val change = Favorites.addMac(emptyList(), "m1", fields(), account("a1", savePassword = true))

        assertEquals(listOf("m1"), change.macs.map { it.id })
        assertEquals("Studio", change.macs.single().title)
        assertEquals(listOf("alice"), change.macs.single().accounts.map { it.user })
        assertTrue(change.unusedPasswords.isEmpty() && change.unusedPins.isEmpty() && change.moves.isEmpty())

        val full = (1..Favorites.MAX_MACS).map { FavoriteMac(id = "m$it", host = "mac$it.local") }
        assertEquals(full, Favorites.addMac(full, "new", fields(), null).macs)
        assertEquals(change.macs, Favorites.addMac(change.macs, "m1", fields(host = "other"), null).macs, "same id")
    }

    @Test
    fun `a Mac without a name is called by its host`() {
        assertEquals("mac.local", FavoriteMac(id = "m", name = "  ", host = "mac.local").title)
    }

    @Test
    fun `removing a Mac lets go of its accounts' passwords and its pinned key`() {
        val macs = listOf(mac("m1", accounts = listOf(account("a1", savePassword = true), account("a2", "bob"))))

        val change = Favorites.removeMac(macs, "m1")

        assertEquals(emptyList<FavoriteMac>(), change.macs)
        assertEquals(setOf(AccountKey("mac.local", 5900, "alice")), change.unusedPasswords, "bob saved none")
        assertEquals(setOf(Endpoint("mac.local", 5900)), change.unusedPins)
    }

    @Test
    fun `a password or a key another favourite still uses stays`() {
        val macs = listOf(
            mac("m1", host = "Mac.local", accounts = listOf(account("a1", savePassword = true))),
            mac("m2", host = "mac.local.", accounts = listOf(account("a2", savePassword = true))),
        )

        val change = Favorites.removeMac(macs, "m1")

        assertTrue(change.unusedPasswords.isEmpty())
        assertTrue(change.unusedPins.isEmpty())
    }

    @Test
    fun `removing an account lets go of its password alone`() {
        val macs = listOf(mac("m1", accounts = listOf(account("a1", savePassword = true), account("a2", "bob", true))))

        val change = Favorites.removeAccount(macs, "a2")

        assertEquals(listOf("a1"), change.macs.single().accounts.map { it.id })
        assertEquals(setOf(AccountKey("mac.local", 5900, "bob")), change.unusedPasswords)
        assertTrue(change.unusedPins.isEmpty())
    }

    @Test
    fun `turning saving off lets go of the password`() {
        val macs = listOf(mac("m1", accounts = listOf(account("a1", savePassword = true))))

        val fields = AccountFields("alice", SessionKind.OWN, QualityChoice.FULL, savePassword = false)

        val change = Favorites.editAccount(macs, "a1", fields)

        assertEquals(QualityChoice.FULL, change.macs.single().accounts.single().quality)
        assertEquals(setOf(AccountKey("mac.local", 5900, "alice")), change.unusedPasswords)
    }

    @Test
    fun `a password follows its account to another user name`() {
        val macs = listOf(mac("m1", accounts = listOf(account("a1", savePassword = true))))

        val fields = AccountFields("alicia", SessionKind.CONSOLE, QualityChoice.ADAPTIVE, savePassword = true)

        val change = Favorites.editAccount(macs, "a1", fields)

        val move = PasswordMove(AccountKey("mac.local", 5900, "alice"), AccountKey("mac.local", 5900, "alicia"))
        assertEquals(listOf(move), change.moves)
        assertEquals(setOf(AccountKey("mac.local", 5900, "alice")), change.unusedPasswords)
        assertEquals(SessionKind.CONSOLE, change.macs.single().accounts.single().kind)
    }

    @Test
    fun `a Mac given another address moves its passwords, lets go of its key and of the network to wake it on`() {
        val macs = listOf(
            mac(
                "m1",
                hardwareAddress = "a4:83:e7:01:02:03",
                wakeNetwork = "192.168.1.0/24",
                accounts = listOf(account("a1", savePassword = true), account("a2", "bob")),
            ),
        )

        val moved = fields(host = "192.168.1.9", port = 5901, address = "a4:83:e7:01:02:03")

        val change = Favorites.editMac(macs, "m1", moved)

        val edited = change.macs.single()
        assertEquals("192.168.1.9", edited.host)
        assertEquals("a4:83:e7:01:02:03", edited.hardwareAddress, "the address the user typed stays")
        assertNull(edited.wakeNetwork)
        assertEquals(listOf("a1", "a2"), edited.accounts.map { it.id })
        assertEquals(
            listOf(PasswordMove(AccountKey("mac.local", 5900, "alice"), AccountKey("192.168.1.9", 5901, "alice"))),
            change.moves,
        )
        assertEquals(setOf(Endpoint("mac.local", 5900)), change.unusedPins)
    }

    @Test
    fun `an edit that keeps the address keeps the key and the network, unless the hardware address changed`() {
        val macs = listOf(mac("m1", hardwareAddress = "a4:83:e7:01:02:03", wakeNetwork = "192.168.1.0/24"))

        val same = fields(name = "Office", host = "MAC.local", address = "a4:83:e7:01:02:03")

        val renamed = Favorites.editMac(macs, "m1", same)
        assertEquals("192.168.1.0/24", renamed.macs.single().wakeNetwork)
        assertEquals("Office", renamed.macs.single().name)
        assertTrue(renamed.unusedPins.isEmpty() && renamed.moves.isEmpty())

        val readdressed = Favorites.editMac(macs, "m1", fields(address = "a4:83:e7:01:02:04"))
        assertEquals("a4:83:e7:01:02:04", readdressed.macs.single().hardwareAddress)
        assertNull(readdressed.macs.single().wakeNetwork)
    }

    @Test
    fun `an account is added to its Mac, and only up to the limit`() {
        val macs = listOf(mac("m1"))

        val added = Favorites.addAccount(macs, "m1", account("a1"))
        assertEquals(listOf("a1"), added.macs.single().accounts.map { it.id })
        assertEquals(added.macs, Favorites.addAccount(added.macs, "m1", account("a1")).macs, "same id")
        assertEquals(macs, Favorites.addAccount(macs, "none", account("a2")).macs)

        val full = listOf(mac("m1", accounts = (1..Favorites.MAX_ACCOUNTS).map { account("a$it", "user$it") }))
        assertEquals(full, Favorites.addAccount(full, "m1", account("more")).macs)
    }

    @Test
    fun `a network is learned only for the address the session reached, and only with a hardware address`() {
        val network = checkNotNull(Ipv4Network.parse("192.168.1.0/24"))
        val macs = listOf(mac("m1", hardwareAddress = "a4:83:e7:01:02:03"), mac("m2", host = "other.local"))

        val learned = Favorites.learnNetwork(macs, "m1", Endpoint("mac.local", 5900), network)
        assertEquals("192.168.1.0/24", learned[0].wakeNetwork)
        assertNull(Favorites.learnNetwork(macs, "m1", Endpoint("moved.local", 5900), network)[0].wakeNetwork)
        assertNull(Favorites.learnNetwork(macs, "m2", Endpoint("other.local", 5900), network)[1].wakeNetwork)
    }

    @Test
    fun `the display chosen is kept with its account`() {
        val macs = listOf(mac("m1", accounts = listOf(account("a1"), account("a2", "bob"))))

        val chosen = Favorites.rememberDisplay(macs, "a2", 7)

        assertEquals(listOf(null, 7), chosen.single().accounts.map { it.display })
        val main = Favorites.rememberDisplay(chosen, "a2", null)
        assertEquals(listOf(null, null), main.single().accounts.map { it.display })
    }

    @Test
    fun `what a file holds is kept within its limits`() {
        val long = "x".repeat(Favorites.MAX_NAME + 1)
        val macs = listOf(
            mac(
                "m1",
                name = long,
                bonjourName = "y".repeat(64),
                hardwareAddress = "nonsense",
                wakeNetwork = "192.168.1.0/24",
            ),
            mac("m1", host = "duplicate.local"),
            mac("", host = "no-id.local"),
            mac("m3", host = "has space"),
            mac("m4", host = "port.local", port = 0),
            mac(
                "m5",
                host = "five.local",
                hardwareAddress = "A4-83-E7-01-02-03",
                wakeNetwork = "192.168.1.7/24",
                bonjourName = " Studio ",
            ),
            mac(
                "m6",
                host = "six.local",
                accounts = listOf(account("a1"), account("a1", "again"), account("a2", ""), account("a3", " padded ")),
            ),
        )

        val checked = Favorites.checked(macs)

        assertEquals(listOf("m1", "m5", "m6"), checked.map { it.id })
        val first = checked[0]
        assertEquals(Favorites.MAX_NAME, first.name.length)
        assertNull(first.bonjourName)
        assertNull(first.hardwareAddress)
        assertNull(first.wakeNetwork, "no network without a hardware address")
        assertEquals("a4:83:e7:01:02:03", checked[1].hardwareAddress)
        assertNull(checked[1].wakeNetwork, "not a network's own address")
        assertEquals("Studio", checked[1].bonjourName)
        assertEquals(listOf("a1"), checked[2].accounts.map { it.id })
    }

    @Test
    fun `an account id belongs to one Mac only`() {
        val macs = listOf(
            mac("m1", accounts = listOf(account("a1"))),
            mac("m2", host = "other.local", accounts = listOf(account("a1", "bob"))),
        )

        assertEquals(listOf(1, 0), Favorites.checked(macs).map { it.accounts.size })
    }

    @Test
    fun `a file's second Mac at an address and second account of a user on a Mac are dropped`() {
        val macs = listOf(
            mac("m1", host = "Mac.local", accounts = listOf(account("a1"), account("a2"), account("a3", "Alice"))),
            mac("m2", host = "mac.local.", accounts = listOf(account("a4", "bob"))),
            mac("m3", host = "mac.local", port = 5901, accounts = listOf(account("a5"))),
        )

        val checked = Favorites.checked(macs)

        assertEquals(listOf("m1", "m3"), checked.map { it.id })
        assertEquals(listOf("a1", "a3"), checked[0].accounts.map { it.id }, "user names are told apart by case")
        assertEquals(listOf("a5"), checked[1].accounts.map { it.id }, "another port is another Mac")
    }

    @Test
    fun `a name keeps to one line and is never cut inside a character`() {
        val emoji = "\uD83D\uDDA5"
        val long = "x".repeat(Favorites.MAX_NAME - 1) + emoji
        val macs = listOf(mac("m1", name = "Studio\n\u0000Mac"), mac("m2", host = "two.local", name = long))

        val checked = Favorites.checked(macs)

        assertEquals("StudioMac", checked[0].name)
        assertEquals("x".repeat(Favorites.MAX_NAME - 1), checked[1].name)
        val edited = Favorites.editMac(checked, "m1", fields(name = " Desk\tTop "))
        assertEquals("DeskTop", edited.macs[0].name)
    }

    @Test
    fun `a Mac is neither added nor moved to the address of another`() {
        val macs = listOf(mac("m1", host = "Mac.local"), mac("m2", host = "other.local"))

        val added = Favorites.addMac(macs, "m3", fields(host = "mac.local."), account("a1"))
        assertEquals(macs, added.macs)
        assertEquals(Refusal.ADDRESS_TAKEN, added.refused)

        val moved = Favorites.editMac(macs, "m2", fields(host = "mac.local"))
        assertEquals(macs, moved.macs)
        assertEquals(Refusal.ADDRESS_TAKEN, moved.refused)

        val otherPort = Favorites.editMac(macs, "m2", fields(host = "mac.local", port = 5901))
        assertNull(otherPort.refused)
        assertEquals(5901, otherPort.macs[1].port)
        assertNull(Favorites.editMac(macs, "m1", fields(host = "MAC.local")).refused, "its own address")
    }

    @Test
    fun `a Mac takes one account of a user`() {
        val macs = listOf(mac("m1", accounts = listOf(account("a1", savePassword = true), account("a2", "bob"))))

        val added = Favorites.addAccount(macs, "m1", account("a3"))
        assertEquals(macs, added.macs)
        assertEquals(Refusal.USER_TAKEN, added.refused)

        val renamed = Favorites.editAccount(macs, "a2", accountFields("alice"))
        assertEquals(macs, renamed.macs)
        assertEquals(Refusal.USER_TAKEN, renamed.refused)
        assertTrue(renamed.moves.isEmpty() && renamed.unusedPasswords.isEmpty())

        val kept = Favorites.editAccount(macs, "a1", accountFields("alice", SessionKind.CONSOLE, true))
        assertNull(kept.refused, "its own user name")
        assertEquals(SessionKind.CONSOLE, kept.macs.single().accounts[0].kind)
        assertNull(Favorites.addAccount(listOf(mac("m2", host = "two.local")) + macs, "m2", account("a4")).refused)
    }

    @Test
    fun `a Mac and an account are found by their ids`() {
        val macs = listOf(mac("m1", accounts = listOf(account("a1"))))

        assertEquals("m1", Favorites.macOfAccount(macs, "a1")?.id)
        assertEquals("alice", Favorites.account(macs, "a1")?.user)
        assertNull(Favorites.account(macs, "a2"))
        assertNull(Favorites.mac(macs, "m2"))
    }

    private fun fields(
        name: String = "Studio",
        host: String = "mac.local",
        port: Int = 5900,
        address: String? = null,
    ) = MacFields(name, host, port, "Studio", address?.let(MacAddress::parse))

    @Suppress("LongParameterList")
    private fun mac(
        id: String,
        host: String = "mac.local",
        port: Int = 5900,
        name: String = "",
        bonjourName: String? = null,
        hardwareAddress: String? = null,
        wakeNetwork: String? = null,
        accounts: List<FavoriteAccount> = emptyList(),
    ) = FavoriteMac(id, name, host, port, bonjourName, hardwareAddress, wakeNetwork, accounts)

    private fun accountFields(user: String, kind: SessionKind = SessionKind.OWN, savePassword: Boolean = false) =
        AccountFields(user, kind, QualityChoice.ADAPTIVE, savePassword)

    private fun account(id: String, user: String = "alice", savePassword: Boolean = false) =
        FavoriteAccount(id, user, savePassword = savePassword)
}
