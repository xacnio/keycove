package dev.xacnio.keycove.formtest

import android.app.Activity
import android.os.Bundle
import android.text.InputType
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView

class SignInActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val pad = (24 * resources.displayMetrics.density).toInt()
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad * 3, pad, pad)
        }
        layout.addView(TextView(this).apply { text = "Example Bank"; textSize = 24f })
        val user = EditText(this).apply {
            hint = "Email"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS
            setAutofillHints(View.AUTOFILL_HINT_USERNAME)
        }
        val password = EditText(this).apply {
            hint = "Password"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            setAutofillHints(View.AUTOFILL_HINT_PASSWORD)
        }
        val result = TextView(this)
        layout.addView(user)
        layout.addView(password)
        layout.addView(Button(this).apply {
            text = "Sign in"
            setOnClickListener {
                result.text = "Signed in as ${user.text}"
                // Ends the form, so the autofill framework offers to save it.
                finish()
            }
        })
        layout.addView(result)
        setContentView(layout)
    }
}
