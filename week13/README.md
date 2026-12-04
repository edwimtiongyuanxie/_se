# Week 13：Lean 數學證明學習心得

## 我已經學會了什麼

經過本週的學習，我已經理解 Lean 是一個**互動式定理證明器（Interactive Theorem Prover）**，也是一個依賴型別（dependent type）的函數式程式語言。它的核心思想是 **Curry-Howard 對應**：  

> **命題即型別（Propositions as Types）**，**證明即程式（Proofs as Programs）**。

這代表在 Lean 裡寫一個證明，本質上就是在寫一個「型別正確的項（term）」，只要型別檢查通過，就保證這個證明是正確的。

## Lean 證明到底在證明什麼？

Lean 證明的不是「計算結果對不對」，而是**數學陳述（statement）的邏輯正確性**。  
例如：

- 「對所有自然數 n, m，n + m = m + n」（加法交換律）
- 「若 P → Q 且 P 成立，則 Q 成立」（modus ponens）
- 「列表的長度滿足某些性質」
- 甚至是複雜的數學定理（如 Feit-Thompson 定理的部分形式化）

當你成功寫出一個 `theorem` 或 `example`，並且 Lean 的型別檢查器沒有報錯時，就代表這個證明在 Lean 的邏輯系統中是**完全嚴密、沒有漏洞**的。

### 簡單範例

```lean
-- 證明 1 + 1 = 2（用定義相等 rfl）
example : 1 + 1 = 2 := rfl

-- 證明加法交換律的一部分（使用 tactics）
theorem add_comm (n m : Nat) : n + m = m + n := by
  induction n with
  | zero => simp
  | succ n ih => simp [Nat.add_succ, ih]
```

上面的證明之所以成立，是因為 Lean 的自然數定義是基於 Peano 公理，`+` 的定義是遞迴的，而 `induction` 策略會自動套用歸納法原理。

## 核心概念我已經理解的部分

1. **依賴型別（Dependent Types）**  
   型別可以依賴值，例如 `Vector α n` 是長度為 n 的向量，型別本身帶有長度資訊。

2. **歸納型別（Inductive Types）**  
   自然數、列表、布林值都是歸納定義的，證明時常用 `induction` 或 `cases`。

3. **策略（Tactics）**  
   `by` 後面的 `simp`、`rw`、`induction`、`apply` 等，是用來「建構證明項」的高階工具，讓我們不用手動寫完整的 lambda 項。

4. **命題邏輯與謂詞邏輯**  
   `∧`（and）、`∨`（or）、`→`（implies）、`∀`、`∃` 都可以直接在 Lean 中表達並證明。

5. **證明即程式的意義**  
   一個證明可以被提取成可執行的程式（proof extraction），或用來保證程式的正確性（例如保證某個函數不會越界）。

## 學習後的體會

以前我以為「證明」就是在紙上寫推理步驟，現在明白：

- 在 Lean 裡，**證明是可以被機器檢查的程式**。
- 只要通過型別檢查，就沒有「跳步」或「直覺」的空間，一切都必須被形式化。
- 這讓數學證明變得可以**重用、模組化、自動檢查**，也是為什麼 Lean 被用在形式化數學（Mathlib）和軟體驗證上。

我已經能看懂基本的 Lean 證明結構，理解它在證明「這個數學陳述在給定的公理系統下是成立的」，而不是在做數值計算。

## 參考

- Lean 官方文件：https://lean-lang.org/
- Theorem Proving in Lean 4
- Mathlib 函式庫

---

*本筆記整理於 Week 13，記錄我對 Lean 證明的理解。*
