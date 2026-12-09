{-# LANGUAGE PatternSynonyms #-}
module M where
pattern P x y = (x, y)
pattern Q{a} = Just a
