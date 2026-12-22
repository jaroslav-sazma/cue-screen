import Testing

struct CoalescingSlotTests {
    @Test func laterValuesJoinUntilTheQueueTakesTheSlot() {
        let slot = CoalescingSlot(1)
        #expect(slot.offer(2, merge: { $0 + $1 }))
        #expect(slot.offer(3, merge: { $0 + $1 }))
        #expect(slot.take() == 6)
        #expect(!slot.offer(4, merge: { $0 + $1 }), "taken: the next value needs a slot of its own")
        #expect(slot.take() == nil)
    }

    @Test func aValueThatDoesNotMergeLeavesTheSlotAsItWas() {
        let slot = CoalescingSlot(1)
        #expect(!slot.offer(2, merge: { _, _ in nil }))
        #expect(slot.take() == 1)
    }
}
