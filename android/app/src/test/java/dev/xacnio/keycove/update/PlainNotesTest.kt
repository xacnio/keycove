// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.update

import org.junit.Assert.assertEquals
import org.junit.Test

class PlainNotesTest {
    @Test
    fun stripsMarkdown() {
        val markdown = "## What's new\r\n\r\n\r\n- **Faster** sync\n* Fixed *two* bugs in `autofill`\n\nSee [the docs](https://keycove.xacnio.dev).\n"
        assertEquals("What's new\n\n• Faster sync\n• Fixed two bugs in autofill\n\nSee the docs.", plainNotes(markdown))
    }

    @Test
    fun keepsPlainText() {
        assertEquals("2 * 3 = 6, file_name_here", plainNotes("2 * 3 = 6, file_name_here"))
    }
}
