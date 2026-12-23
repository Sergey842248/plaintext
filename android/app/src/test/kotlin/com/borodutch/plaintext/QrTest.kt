package com.borodutch.plaintext

import com.google.zxing.BinaryBitmap
import com.google.zxing.LuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import org.junit.Assert.assertEquals
import org.junit.Test

class QrTest {
    /** What a camera reads off the code: each module 8 pixels wide, with a margin around it. */
    private fun seen(text: String): String {
        val m = qrMatrix(text)
        val side = (m.width + 8) * 8
        val dark = { x: Int, y: Int -> (x / 8 - 4).let { mx -> (y / 8 - 4).let { my -> mx in 0..<m.width && my in 0..<m.height && m.get(mx, my) } } }
        val source = object : LuminanceSource(side, side) {
            override fun getRow(y: Int, row: ByteArray?) = ByteArray(side) { if (dark(it, y)) 0 else -1 }
            override fun getMatrix() = ByteArray(side * side) { if (dark(it % side, it / side)) 0 else -1 }
        }
        return QRCodeReader().decode(BinaryBitmap(HybridBinarizer(source))).text
    }

    @Test
    fun codesReadBackInAnyScript() {
        for (text in listOf("plaintext:pair:abc", """WIFI:T:WPA;S:a\;b\,c\:d\"e\\f;P:p\;\,\:;;""", "WIFI:T:WPA;S:Café 北京 📶;P:пароль-ß;;")) assertEquals(text, seen(text))
    }
}
