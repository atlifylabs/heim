package com.atlify.heim

import org.junit.Assert.assertEquals
import org.junit.Test

class CapacityTest {
    @Test fun formatsEmptyAndLargeHomes() {
        assertEquals("0 B", capacity(0))
        assertEquals("1.5 KiB", capacity(1536))
        assertEquals("2.0 MiB", capacity(2L shl 20))
        assertEquals("8.0 GiB", capacity(8L shl 30))
    }
}
