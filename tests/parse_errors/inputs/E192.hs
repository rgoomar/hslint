{-# LANGUAGE TypeFamilies, ImplicitParams #-}
module M where
f g True = let ?x  ?x + 1
           in f g g False
