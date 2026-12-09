{-# LANGUAGE PolyKinds, KindSignatures #-} 
data Set (cxt :: * -> *) a = Set [a]
